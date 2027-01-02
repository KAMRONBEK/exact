//! What the packaged runner performs (LLP 1271.000 D3).
//!
//! These lists name what is accepted. A new style, property, event or command
//! is therefore refused until a change adds it here with its behaviour.
use crate::App;
use exact_core_plan::{
    native_tables::plan_uses_menu_placement, AdmissionSite, BindingKey, Mounts, StyleColumn,
};
use exact_plan::{BindingKind, BindingsRow, EventKind, NodesId, NodesRow, Plan, Value};
use exact_schema::{NodeType, PropId, StyleId};
use std::collections::{BTreeMap, BTreeSet};

mod drops;
mod family;
mod lists;
mod menus;
mod pan;
mod paste;
pub(crate) mod protocol;
#[cfg(feature = "share")]
mod share;
mod styles;
use lists::*;
use menus::{hint, Menus, MENU};
use styles::{ANY, ONLY, UNFRAMED, VALUES};

const REFRESH: &str = "This Windows program cannot handle `refresh` or `refreshing`. Build the app with `exact build windows` to link `pull-refresh`.";

/// The smallest prebuilt program that covers a plan (LLP 1271.000 D1).
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Runner {
    Plain,
    Standard,
    #[cfg(feature = "picture-cache")]
    PictureCache,
    /// Everything in `Standard`, and the player of declared sounds (LLP 1096 D13).
    #[cfg(feature = "sounds")]
    Sounds,
    #[cfg(feature = "app-code")]
    AppCode,
    #[cfg(feature = "app-code")]
    AppCodeHttp,
    Script,
    #[cfg(all(feature = "script", feature = "app-code"))]
    ScriptAppCode,
    #[cfg(all(feature = "script", feature = "app-code"))]
    ScriptAppCodeHttp,
    /// Everything in `Script`, and WebView2 for an `iframe` (LLP 1271.009).
    Web,
    /// Everything in `Web`, and the reader of `event_streams` (LLP 1016.000 D11).
    Streams,
    /// Everything in `Streams`, and the client of WebSocket sources (LLP 1016.000 D14).
    Sockets,
    #[cfg(feature = "video")]
    /// Everything in `Sockets`, and the players of `video` (LLP 1042).
    Video,
}

impl Runner {
    /// What `exact setup` asks for. `PictureCache` and `Sounds` are installed only for the apps
    /// that need them.
    pub const GENERAL: [Self; 6 + cfg!(feature = "video") as usize] = [
        Self::Plain,
        Self::Standard,
        Self::Script,
        Self::Web,
        Self::Streams,
        Self::Sockets,
        #[cfg(feature = "video")]
        Self::Video,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Plain => "plain",
            Self::Standard => "standard",
            #[cfg(feature = "picture-cache")]
            Self::PictureCache => "picture-cache",
            #[cfg(feature = "sounds")]
            Self::Sounds => "sounds",
            #[cfg(feature = "app-code")]
            Self::AppCode => "app-code",
            #[cfg(feature = "app-code")]
            Self::AppCodeHttp => "app-code-http",
            Self::Script => "script",
            #[cfg(all(feature = "script", feature = "app-code"))]
            Self::ScriptAppCode => "script-app-code",
            #[cfg(all(feature = "script", feature = "app-code"))]
            Self::ScriptAppCodeHttp => "script-app-code-http",
            Self::Web => "web",
            Self::Streams => "streams",
            Self::Sockets => "sockets",
            #[cfg(feature = "video")]
            Self::Video => "video",
        }
    }

    /// The executable beside the CLI, without its extension.
    pub fn program(self) -> String {
        format!("exact-windows-{}", self.name())
    }
}

/// Why the runner declines a plan, and where the author wrote it.
#[derive(Clone, Debug)]
pub struct Refusal {
    pub message: String,
    pub sites: Vec<AdmissionSite>,
}

impl From<String> for Refusal {
    fn from(message: String) -> Self {
        Self {
            message,
            sites: Vec::new(),
        }
    }
}

struct Report<'a> {
    plan: &'a Plan,
    refusals: Vec<Refusal>,
    /// The page has a control or a style that the plain program does not draw.
    controls: bool,
    head: bool,
    /// Some box has a transform.
    scales: bool,
    /// Something plays a transition or an animation, or waits for the end of one.
    moves: bool,
    /// The styles that require a painted subtree, including an exit that only fades.
    moved: BTreeMap<NodesId, styles::Moves>,
    uniform: bool,
    menus: Menus<'a>,
    /// The ids that `interestfor` names, and the elements that have them.
    hints: BTreeSet<&'a str>,
    tips: BTreeSet<NodesId>,
}

/// The literal text of a node's property.
fn literal<'a>(plan: &'a Plan, node: &NodesRow, prop: PropId) -> Option<&'a str> {
    let mut bindings = node.bindings.iter().map(|id| plan.binding(id));
    let found = bindings.find(|b| b.is_prop(prop))?;
    found.direct_text(plan).map(str::trim)
}

impl Report<'_> {
    /// One finding for each construct, with every place that uses it.
    fn refuse(&mut self, message: String, site: Option<AdmissionSite>) {
        match self.refusals.iter_mut().find(|r| r.message == message) {
            Some(found) => found.sites.extend(site),
            None => self.refusals.push(Refusal {
                message,
                sites: site.into_iter().collect(),
            }),
        }
    }

    /// Why the pointer events of an element would not reach it.
    fn unheard(&self, kind: NodeType, node: &NodesRow) -> Option<&'static str> {
        if kind == NodeType::TextInput && !exact_core_plan::color_input(self.plan, node) {
            return Some(FIELD_POINTER);
        }
        let around = exact_core_plan::ancestor_nodes(self.plan, node.parent, node.arm);
        self.run(kind, &around).then_some(RUN_POINTER)
    }

    /// Whether this is a `text` inside another one, which the painter draws as one paragraph.
    fn run(&self, kind: NodeType, around: &[NodesId]) -> bool {
        let mut around = around.iter().map(|&id| self.plan.node(id).node_type);
        kind == NodeType::Text && around.any(|n| n == NodeType::Text as u8)
    }

    /// Whether the element acts on a press of its own. The value of a bound href may
    /// change at runtime.
    fn acts(&self, node: &NodesRow) -> bool {
        exact_core_plan::handles(self.plan, node, EventKind::Press)
            || exact_core_plan::node_bindings(self.plan, node)
                .any(|b| b.is_prop(PropId::Href) && b.direct_text(self.plan) != Some(""))
    }

    /// Why an element would not take the focus that its `tabindex` asks for.
    fn unfocusable(&self, kind: NodeType, node: &NodesRow, tip: bool) -> Option<&'static str> {
        if literal(self.plan, node, PropId::SemanticTag) == Some("option") {
            return Some(OPTION_FOCUS);
        }
        // These take the focus without a `tabindex` too.
        let control = match kind {
            NodeType::Pressable | NodeType::TextInput | NodeType::WebView => true,
            NodeType::Control => literal(self.plan, node, PropId::Type) != Some("progress"),
            NodeType::Text | NodeType::View => self.acts(node),
            _ => false,
        };
        if control && self.tips.is_empty() {
            return None;
        }
        let around = exact_core_plan::ancestor_nodes(self.plan, node.parent, node.arm);
        if tip || around.iter().any(|id| self.tips.contains(id)) {
            return Some(HINT_FOCUS);
        }
        if control {
            return None;
        }
        if self.run(kind, &around) {
            return Some(RUN_FOCUS);
        }
        let presses = |id: &NodesId| {
            let around = self.plan.node(*id);
            around.node_type == NodeType::Pressable as u8 || self.acts(&around)
        };
        around.iter().any(presses).then_some(INNER_FOCUS)
    }

    /// Explain why a native element cannot follow the picture of its box.
    fn misplaced(&self, id: NodesId, kind: NodeType, node: &NodesRow) -> Option<String> {
        let dialog =
            |node: &NodesRow| literal(self.plan, node, PropId::SemanticTag) == Some("dialog");
        let leaves = |b: BindingsRow| {
            let flows = |v: &Value| matches!(v.as_str(), Some("static" | "relative" | "absolute"));
            let values = exact_core_plan::literal_values(self.plan, &b);
            b.is_style(StyleId::PositionType) && !values.is_some_and(|all| all.iter().all(flows))
        };
        let element = match kind {
            NodeType::TextInput if !exact_core_plan::color_input(self.plan, node) => "a text field",
            NodeType::WebView => "an `iframe`",
            NodeType::Canvas => "a `canvas`",
            NodeType::Video => "a `video`",
            NodeType::ScrollView => "a `scroll`",
            NodeType::List => "a list",
            NodeType::Control if literal(self.plan, node, PropId::Type) == Some("range") => {
                "a slider"
            }
            _ if dialog(node) => "a `dialog`",
            _ if exact_core_plan::node_bindings(self.plan, node).any(leaves) => {
                "a sticky or fixed box"
            }
            _ => return None,
        };
        // A dialog cuts off its own path. Other calls can still be in a transformed box.
        let mut cache = Default::default();
        let mounts: Mounts = Mounts::new(self.plan, &mut cache);
        let stop = |id, _, _| dialog(&self.plan.node(id));
        let around = mounts.ancestors_until(Some(id), None, None, stop);
        if around
            .iter()
            .any(|id| self.moved.get(id).is_some_and(|m| m.exit))
        {
            return Some(format!("Windows cannot keep {element} in an exit picture. Keep it outside the box with `-exact-exit-animation`, or remove that style."));
        }
        let transformed = around.into_iter().any(|id| {
            self.moved.contains_key(&id)
                || exact_core_plan::presentation::transforms_box(self.plan, &self.plan.node(id))
        });
        let where_to = if dialog(node) {
            "inside the `dialog`"
        } else {
            "that does not contain it"
        };
        transformed.then(|| format!("Windows does not scale, turn or move {element}. Move `translate`, `rotate`, `scale`, `transform` or the `animation` that changes them to a box {where_to}."))
    }

    /// Whether a key can come to an element: it, or one inside it, can have the focus.
    fn hears_keys(&self, kind: NodeType, node: &NodesRow) -> bool {
        let mut bindings = node.bindings.iter().map(|id| self.plan.binding(id));
        let stops = bindings.any(|b| b.is_prop(PropId::TabIndex));
        match kind {
            // The document in it takes the keys.
            NodeType::WebView => false,
            _ if stops => true,
            NodeType::Text => exact_core_plan::has_press_action(self.plan, node),
            NodeType::Image | NodeType::Svg => false,
            NodeType::Control => literal(self.plan, node, PropId::Type) != Some("progress"),
            _ => true,
        }
    }

    fn node(&mut self, id: NodesId, node: &NodesRow, leaf: &dyn Fn(NodesId) -> bool) {
        let site = AdmissionSite::Node(id);
        let Some(kind) = NodeType::from_wire(node.node_type) else {
            return self.refuse("Windows does not know this element.".into(), Some(site));
        };
        // The vector compiler checks a drawing's parts and paint.
        if kind.is_svg_element() {
            return;
        }
        #[cfg(feature = "surfaces")]
        let canvas = kind == NodeType::Canvas && node.surface.is_some();
        #[cfg(not(feature = "surfaces"))]
        let canvas = false;
        if kind == NodeType::Canvas && !canvas && exact_core_plan::uses_canvas_capture(self.plan) {
            let message = "On Windows give `captureScreenshot` the id of a `canvas` with a Rust drawer listed in `surfaces` in app.json.";
            return self.refuse(message.into(), Some(site));
        }
        if !canvas
            && !NODES.contains(&kind)
            && !(cfg!(feature = "video") && kind == NodeType::Video)
        {
            let name = kind.name();
            return self.refuse(format!("Windows does not show `{name}` yet."), Some(site));
        }
        if kind == NodeType::Head {
            let first = !std::mem::replace(&mut self.head, true);
            if !first || !exact_core_plan::permanent_title(self.plan, node) {
                self.refuse(HEAD.into(), Some(site));
            }
        }
        let hears = |kinds: &[EventKind]| {
            let mut events = node.handlers.iter().map(|id| self.plan.handler(id).event);
            events.any(|event| kinds.contains(&event))
        };
        let accepted = match kind {
            NodeType::Control => CONTROLS,
            NodeType::TextInput => FIELDS,
            _ => &[],
        };
        if !accepted.is_empty() {
            let bindings = node.bindings.iter().map(|id| self.plan.binding(id));
            let mut types =
                bindings.filter(|b| b.kind == BindingKind::Prop && b.id == PropId::Type as u16);
            // An input without a type takes plain text.
            let types = match types.next() {
                Some(b) => exact_core_plan::literal_values(self.plan, &b),
                None if kind == NodeType::TextInput => Some(Vec::new()),
                None => None,
            };
            let names = types.as_ref().map(|all| all.iter().map(Value::as_str));
            match names {
                Some(names) => {
                    for name in names {
                        let name = name.unwrap_or("untyped");
                        self.controls |= !["button", "submit"].contains(&name);
                        if kind == NodeType::TextInput
                            && !matches!(name, "text" | "search" | "email" | "url" | "tel")
                            && exact_core_plan::node_bindings(self.plan, node)
                                .any(|b| b.is_prop(PropId::Decorations))
                        {
                            self.refuse(format!("Windows cannot draw `decorations` on a `{name}` input. Remove `decorations` or use a plain `textarea`."), Some(site));
                        }
                        if name == "password" && hears(&[EventKind::Compositionstart]) {
                            self.refuse("Windows disables composition in a password field. Remove `compositionstart` and handle `input` instead.".into(), Some(site));
                        }
                        if name == "color" && !exact_core_plan::color_input(self.plan, node) {
                            self.refuse(COLOUR_TYPE.into(), Some(site));
                        }
                        if name == "color"
                            && hears(&[EventKind::Compositionstart, EventKind::Submit])
                        {
                            self.refuse(COLOUR_EVENTS.into(), Some(site));
                        }
                        if accepted.contains(&name) {
                            continue;
                        }
                        let message = format!("Windows does not operate `{name}` controls yet.");
                        self.refuse(message, Some(site));
                    }
                }
                None => self.refuse("Windows needs a literal control type.".into(), Some(site)),
            }
        }
        self.drops(kind, node, site);
        if hears(POINTER) {
            if let Some(why) = self.unheard(kind, node) {
                self.refuse(why.into(), Some(site));
            }
        }
        self.pan(kind, node, site);
        let keys = [EventKind::Key, EventKind::Keycapture, EventKind::Keyup];
        if hears(&keys) && !self.hears_keys(kind, node) {
            self.refuse(UNFOCUSED.into(), Some(site));
        }
        if self.unlisted(kind, node) {
            return self.refuse(menus::PART.into(), Some(site));
        }
        // A tooltip of the system shows text alone.
        if !self.tips.is_empty() && !matches!(kind, NodeType::View | NodeType::Text) {
            let around = exact_core_plan::ancestor_nodes(self.plan, node.parent, node.arm);
            if around.iter().any(|id| self.tips.contains(id)) {
                self.refuse(HINT.into(), Some(site));
            }
        }
        if self.scales {
            if let Some(why) = self.misplaced(id, kind, node) {
                self.refuse(why, Some(site));
            }
        }
        if literal(self.plan, node, PropId::SemanticTag) == Some("dialog")
            && styles::fades_card(self.plan, node)
        {
            self.refuse("Windows draws the card of a `dialog` without a `background-color`, and does not animate it. Give the `dialog` a literal `background-color` that is not transparent, or move `transition` and `animation` to a box inside it.".into(), Some(site));
        }
        let tip = self.tips.contains(&id);
        for index in node.bindings.iter() {
            let binding = self.plan.binding(index);
            let site = AdmissionSite::NodeBinding(id, index);
            if kind == NodeType::TextInput && binding.is_prop(PropId::Markup) {
                if literal(self.plan, node, PropId::SemanticTag) != Some("textarea")
                    || !matches!(binding.direct_text(self.plan), Some("markdown" | "none"))
                {
                    self.refuse("On Windows use literal `markup=\"markdown\"` on a `textarea` or omit `markup`.".into(), Some(site));
                }
                continue;
            }
            if binding.is_prop(PropId::Decorations) {
                if kind != NodeType::TextInput {
                    self.refuse("Windows draws `decorations` only on fields. Remove `decorations` from `text` or build for iOS, macOS or the web.".into(), Some(site));
                } else if let Err(reason) = exact_core_link::check_node_decorations(
                    self.plan,
                    node,
                    exact_core_plan::AdmissionHost::Portable,
                ) {
                    self.refuse(reason, Some(site));
                }
                continue;
            }
            if canvas && binding.is_prop(PropId::InputMode) {
                let modes = exact_core_plan::literal_values(self.plan, &binding);
                let supported = |value: &Value| {
                    value.as_str().is_some_and(|s| {
                        s.eq_ignore_ascii_case("text") || s.eq_ignore_ascii_case("none")
                    })
                };
                if !modes.is_some_and(|all| all.iter().all(supported)) {
                    let why = "Use `text` or `none` for `inputmode` on a canvas.";
                    self.refuse(why.into(), Some(site));
                }
                continue;
            }
            if canvas && binding.is_style(StyleId::TouchAction) {
                let value = exact_core_plan::literal_value(self.plan, &binding);
                if !matches!(
                    value.as_ref().and_then(|v| v.as_str()),
                    Some("auto" | "none" | "pan-x" | "pan-y")
                ) {
                    let why =
                        "Use auto, none, pan-x or pan-y as a literal touch-action on a canvas.";
                    self.refuse(why.into(), Some(site));
                }
                continue;
            }
            if self.pan_binding(node, &binding, site) {
                continue;
            }
            if binding.kind == BindingKind::Style && binding.id == StyleId::Fit as u16 {
                let mut cache = Default::default();
                let mounts: Mounts = Mounts::new(self.plan, &mut cache);
                if !exact_core_plan::shrinks_one_line(&mounts, id, &binding, leaf) {
                    self.refuse(FIT.into(), Some(site));
                }
                continue;
            }
            // The host draws the default surface of a popover.
            if (tip || self.menus.holds(id)) && binding.is_prop(PropId::DefaultSurface) {
                continue;
            }
            if (tip || self.menus.holds(id)) && binding.is_style(StyleId::PositionArea) {
                self.placement(&binding, site);
                continue;
            }
            if (binding.is_prop(PropId::Accept)
                || binding.is_prop(PropId::Multiple)
                || binding.is_prop(PropId::Webkitdirectory))
                && exact_core_plan::file_input(self.plan, node)
            {
                continue;
            }
            if binding.is_prop(PropId::Name)
                && kind == NodeType::Control
                && literal(self.plan, node, PropId::Type) == Some("radio")
            {
                continue;
            }
            if binding.is_prop(PropId::NavigationSplit) {
                let has =
                    |prop| exact_core_plan::node_bindings(self.plan, node).any(|b| b.is_prop(prop));
                let pane = has(PropId::NavigationKey) && !has(PropId::NavigationBack);
                if let Err(why) = exact_linux_api::navigation_split(self.plan, &binding, pane) {
                    self.refuse(why.into(), Some(site));
                }
                continue;
            }
            if binding.is_prop(PropId::Target) {
                if !exact_core_plan::opens_apart(self.plan, node, &["https://", "http://"]) {
                    self.refuse(BLANK.into(), Some(site));
                }
                continue;
            }
            if binding.is_prop(PropId::Rel) && exact_core_plan::marks_search_tab(self.plan, node) {
                continue;
            }
            // The compiler marks an option with two texts by its rows.
            if binding.is_prop(PropId::Rows)
                && exact_core_plan::option_lines(self.plan).any(|option| option == id)
            {
                continue;
            }
            if exact_core_plan::presentation::optional_sidebar(self.plan, node, &binding) {
                continue;
            }
            if let Some(why) = exact_core_plan::spin_value_refusal(&binding, "Windows") {
                if !exact_core_plan::is_own_spinbutton(self.plan, node) {
                    self.refuse(why, Some(site));
                }
                continue;
            }
            if let Some(why) =
                exact_core_plan::swipes::delete_refusal(self.plan, &binding, "Windows")
            {
                self.refuse(why, Some(site));
                continue;
            }
            // A grouped list names a size for the switch in a row. Only the Mac has a smaller one
            // there, and Windows draws its one size.
            if exact_core_plan::implicit_control_size(&binding) {
                continue;
            }
            match MENU.iter().any(|p| binding.is_prop(*p)) {
                true => self.menu(node, &binding, site),
                false if binding.is_prop(PropId::TabIndex) => {
                    if let Some(why) = self.unfocusable(kind, node, tip) {
                        self.refuse(why.into(), Some(site));
                    }
                }
                // Pages change at once. The shared painter reads the dialog's tint. A frame without
                // a height always takes that of its document.
                false
                    if binding.is_prop(PropId::Dataset)
                        && (exact_core_plan::page_motion::only_blocks(self.plan, node)
                            || exact_core_plan::backdrops::only_block(self.plan, node)
                            || exact_core_plan::presentation::only_fits_document(
                                self.plan, node,
                            )
                            || exact_core_plan::presentation::only_hint_size(self.plan, node)
                                .is_some()) => {}
                false => self.binding(kind, &binding, site),
            }
        }
        if exact_core_plan::lists::follows_unwindowed_end(self.plan, id) {
            self.refuse(FOLLOW.into(), Some(site));
        }
    }

    fn binding(&mut self, on: NodeType, b: &BindingsRow, site: AdmissionSite) {
        match b.kind {
            BindingKind::Style => match StyleId::from_bit(b.id.into()) {
                Some(style) => self.style(on, style, b, site),
                None => self.refuse("Windows does not know this style.".into(), Some(site)),
            },
            BindingKind::Prop => match PropId::from_wire(b.id) {
                Some(_) if exact_core_plan::presentation::authored_swipe_group(self.plan, b) => {
                    self.refuse(
                        "Windows does not support SwipeActions. Use explicit action buttons."
                            .into(),
                        Some(site),
                    )
                }
                Some(PropId::AccessibilityKeyShortcuts) => {
                    // Windows takes its own key and F10, and Alt with a letter opens a menu.
                    let sent = |chord: &str| {
                        !chord.contains("Meta+")
                            && (!chord.contains("Alt+") || chord.contains("Arrow"))
                            && !chord.ends_with("F10")
                    };
                    let keys = |v: &Value| {
                        let mut chords = v.as_str().unwrap_or("").split_whitespace().peekable();
                        chords.peek().is_none() || chords.any(sent)
                    };
                    let values = exact_core_plan::literal_values(self.plan, b);
                    if values.is_some_and(|all| !all.iter().all(keys)) {
                        self.refuse(CHORD.into(), Some(site));
                    }
                }
                Some(PropId::Decorations | PropId::DecorationStyles) => (),
                Some(PropId::ButtonStyle)
                    if on == NodeType::Control
                        && exact_core_plan::binding_closed_values(self.plan, b, |v| {
                            exact_schema::button_style(v.as_str()?).map(|_| ())
                        }).is_some() =>
                {
                    self.controls = true;
                }
                Some(PropId::Refreshing) if cfg!(feature = "pull-refresh") => (),
                Some(prop) if PROPS.contains(&prop) => (),
                // A slider marks its suggestions. A text field cannot offer any.
                Some(PropId::List) if on == NodeType::Control => (),
                Some(prop) if on == NodeType::TextInput && FIELD.contains(&prop) => (),
                #[cfg(feature = "video")]
                Some(prop) if on == NodeType::Video && VIDEO.contains(&prop) => (),
                Some(prop) if on == NodeType::Image && IMAGE.contains(&prop) => (),
                Some(prop) if on == NodeType::Svg && VECTOR.contains(&prop) => (),
                Some(prop) if on == NodeType::WebView && FRAME.contains(&prop) => (),
                Some(prop) => self.refuse(
                    match prop.widget_aria() {
                        Some(attr) => {
                            format!(
                                "Windows does not support `{}`. Remove it for Windows.",
                                attr.name
                            )
                        }
                        None if matches!(prop, PropId::WritingTools | PropId::KeyboardContext | PropId::KeyboardAccessory | PropId::TextAxis | PropId::Screencapture | PropId::Screenbrightness) => {
                            exact_core_plan::lists::repair_for(&format!("prop.{}", prop.name()))
                                .expect("a repair")
                                .into()
                        }
                        None if prop == PropId::Refreshing => REFRESH.into(),
                        None if prop == PropId::SmartInsertDelete => {
                            "Only iOS and macOS turn off the spaces around a pasted word. Omit `-exact-smart-insert-delete` from the Windows entry.".into()
                        }
                        None if prop == PropId::DropReject => drops::REJECT.into(),
                        None if prop == PropId::TransferType => {
                            "Windows does not drag an item from one element to another. Put a Move button beside it.".into()
                        }
                        None => format!("Windows does not support the property `{}` yet.", exact_linux_api::spelling::property(prop)),
                    },
                    Some(site),
                ),
                None => self.refuse("Windows does not know this property.".into(), Some(site)),
            },
        }
    }
}

const FOLLOW: &str = "Windows follows the end of a virtualized list only. Put the rows in a `list virtualized=true`, or remove `scrollFollowEnd` for Windows.";

const FIT: &str =
    "Put `text-fit` on a `text` that has a literal `white-space=\"nowrap\"` and no elements inside it. To shrink the title of a `button`, put that `text` in a `button appearance=\"none\"`. Windows keeps the font size of any other text. To cut a long line off, use `white-space=\"nowrap\" overflow=\"hidden\" text-overflow=\"ellipsis\"`.";

const COLOUR_TYPE: &str =
    "Windows cannot turn a text field into a `color` input. Write each `input` with a literal `type` and choose between them with `if`.";

const COLOUR_EVENTS: &str =
    "A `color` input opens a dialog on Windows and does not send `submit` or `compositionstart`. Handle `change` instead.";

const PICKER: &str =
    "On Windows, `showPicker` opens a file input, a `color` input or a `select`. Give it the `id` of one. A `color` input and a `select` cannot have `display=\"none\"`.";

const HEAD: &str =
    "Windows shows the title of one `head`, directly under the root view and outside any `if`.";

const CHORD: &str =
    "Windows does not give an app these keys. Write `Mod` in place of `Meta` in `aria-keyshortcuts`, use `Alt` only with an arrow key and leave F10 out.";

const HINT: &str =
    "Windows shows a hint as text in a tooltip of the system. Put only `text` in the element that `interestfor` names, or show a picture and a control in a `dialog`.";

const UNFOCUSED: &str =
    "Windows sends `keydown`, `keyup` and `keycapture` to the element that has the focus and to those around it. This element never has the focus. Put the action on a field, a button or the root of the page, or give an element other than an `iframe` a `tabindex`.";

const FIELD_FOCUS: &str =
    "Windows sends `focus` and `blur` only from a text `input` or a `textarea`. Move them there.";

const RUN_FOCUS: &str =
    "Windows gives no focus to a `text` inside another `text` unless it has a `press` or a nonempty `href`. Put `tabindex` on the outer `text`, or put this `text` beside it in a `row`.";

const HINT_FOCUS: &str =
    "Windows shows the hint in a system tooltip that cannot take focus. Put `tabindex` on the element with `interestfor` instead.";

const OPTION_FOCUS: &str =
    "Windows gives no focus of its own to an `option`. Put `tabindex` on the `select` or the `input` that offers it.";

const INNER_FOCUS: &str =
    "Windows gives no focus of its own to a part of a button, a link or an element with `press`. A screen reader reads those as one. Put `tabindex` on the outer element, or put this element beside it.";

const FIELD_POINTER: &str =
    "Windows does not send `pointerdowncapture`, `pointerdown`, `pointermove`, `pointerup`, `pointercancel` or `contextmenu` from a text field, because the field takes the mouse while it has the focus. Use `input` and `change`.";

const RUN_POINTER: &str =
    "Windows does not send `pointerdowncapture`, `pointerdown`, `pointermove`, `pointerup`, `pointercancel` or `contextmenu` from a `text` inside another `text`. Put the handlers on the outer `text`, or put this `text` beside it in a `row`.";

const BLANK: &str =
    "Windows opens a link with `target=\"_blank\"` or `window` to a page of the app in another window, and one with `target=\"_blank\"` to the web in the person's browser. Start its `href` with / in an app with `routes`, or with https:// for the browser. Otherwise remove `target` or `window`.";

const OVERLAY: &str =
    "An overlay covers the screen, so Windows opens no other window of its app. Remove `openWindow`, and `target=\"_blank\"` or `window` on links, or remove `\"kind\": \"overlay\"` under `host.windows.window` in app.json.";

const OVERFLOW: &str =
    "Windows scrolls only a `scroll` or a list. Use one in place of `overflow` on this element.";

/// What stops a box from becoming a scroll view, for the compiler's search. Each place goes to
/// `site`.
pub fn scrolling(plan: &Plan, app: &App, site: &mut dyn FnMut(AdmissionSite, &str)) -> Vec<String> {
    let mut refusals = admit(plan, app).err().unwrap_or_default();
    refusals.retain(|r| r.message != OVERFLOW);
    for refusal in &refusals {
        let sites = refusal.sites.iter();
        sites.for_each(|&id| site(id, &refusal.message));
    }
    refusals.into_iter().map(|r| r.message).collect()
}

#[cfg(feature = "video")]
pub mod video;

/// Choose the program for a plan, or name everything that it cannot perform.
pub fn admit(plan: &Plan, app: &App) -> Result<Runner, Vec<Refusal>> {
    let surfaces = cfg!(feature = "surfaces") && !plan.surfaces.is_empty();
    let hints = exact_linux_api::hints::named(plan);
    let nodes = plan.nodes.iter().enumerate();
    let tips = nodes
        .filter(|(_, node)| hint(plan, node, &hints))
        .map(|(index, _)| NodesId(index as u32));
    let nodes = plan.nodes.iter().enumerate();
    let mut moved: BTreeMap<_, _> = nodes
        .filter_map(|(index, node)| Some((NodesId(index as u32), styles::moves(plan, &node)?)))
        .collect();
    let scales = |look: &exact_plan::LooksRow| {
        let mut rows = look.bindings.iter();
        rows.any(|id| plan.binding(id).is_style(StyleId::Scale))
    };
    for look in plan.looks.iter().filter(|look| scales(look)) {
        moved.entry(look.node).or_default();
    }
    let mut report = Report {
        plan,
        tips: tips.collect(),
        refusals: Vec::new(),
        controls: false,
        head: false,
        scales: !moved.is_empty()
            || (plan.bindings.iter()).any(|b| exact_core_plan::presentation::transform_binding(&b)),
        moves: (plan.bindings.iter())
            .any(|b| b.is_style(StyleId::PressOpacity) || b.is_style(StyleId::PressOpacityTo)),
        moved,
        uniform: app.uniform,
        menus: Menus::read(plan),
        hints,
    };
    if exact_core_plan::host_facts::navigation_reader(plan).is_some() {
        report.refuse(
            format!("Windows {}", exact_core_plan::host_facts::NAVIGATION_REMEDY),
            None,
        );
        return Err(report.refusals);
    }
    #[cfg(feature = "video")]
    let video = match video::Videos::read(plan, app) {
        Ok(source) => source.is_some(),
        Err(error) => {
            report.refusals.push(error);
            false
        }
    };
    #[cfg(not(feature = "video"))]
    let video = false;
    #[cfg(feature = "surfaces")]
    for row in plan.surfaces.iter() {
        let name = plan.str(row.name);
        if !app.surfaces.iter().any(|s| s == name) {
            report.refuse(
                format!("Name the Rust type of surface {name:?} under surfaces in app.json."),
                None,
            );
        }
    }
    report.visibility();
    let status = plan_uses_menu_placement(plan, "status");
    let leaf = exact_core_plan::leaf_test(plan);
    for (index, node) in plan.nodes.iter().enumerate() {
        report.node(NodesId(index as u32), &node, &leaf);
    }
    let owners = std::cell::LazyCell::new(|| {
        let mut owners = vec![None; plan.handlers.len()];
        for (index, node) in plan.nodes.iter().enumerate() {
            for id in node.handlers.iter() {
                owners[id.0 as usize].get_or_insert(index);
            }
        }
        owners
    });
    for (index, handler) in plan.handlers.iter().enumerate() {
        #[cfg(feature = "pull-refresh")]
        if handler.event == EventKind::Refresh {
            continue;
        }
        if !EVENTS.contains(&handler.event) {
            let owner = owners[index];
            #[cfg(feature = "video")]
            if video && MEDIA_EVENTS.contains(&handler.event) {
                let node = owner.map(|n| NodesId(n as u32));
                if !node.is_some_and(|n| plan.node(n).node_type == NodeType::Video as u8) {
                    report.refuse(
                        format!(
                            "Windows sends `{}` only from the app's `video`. Move it there.",
                            handler.event.name()
                        ),
                        node.map(AdmissionSite::Node),
                    );
                }
                continue;
            }
            if cfg!(feature = "surfaces")
                && handler.event == EventKind::Capture
                && owner.is_some_and(|n| plan.node(NodesId(n as u32)).surface.is_some())
            {
                continue;
            }
            let field = |n: usize| {
                let node = plan.node(NodesId(n as u32));
                node.node_type == NodeType::TextInput as u8
                    && !exact_core_plan::color_input(plan, &node)
            };
            if matches!(handler.event, EventKind::Focus | EventKind::Blur)
                && owner.is_some_and(field)
            {
                continue;
            }
            let popover = owner.map(|n| NodesId(n as u32)).filter(|&n| {
                handler.event == EventKind::Toggle
                    && exact_core_plan::node_bindings(plan, &plan.node(n))
                        .any(|b| b.is_prop(PropId::Popover))
            });
            if popover.is_some_and(|n| report.menus.holds(n)) {
                continue;
            }
            if handler.event == EventKind::Paste {
                let node = owner.map(|n| NodesId(n as u32));
                if let Some(why) = paste::refusal(plan, node, &handler) {
                    report.refuse(why.into(), node.map(AdmissionSite::Node));
                }
                continue;
            }
            let swipe = handler.event == EventKind::Toggle
                && owner.is_some_and(|n| {
                    let node = plan.node(NodesId(n as u32));
                    exact_core_plan::presentation::has_swipe(plan, &node)
                });
            report.refuse(
                if popover.is_some() {
                    menus::TOGGLE.into()
                } else if swipe {
                    "Windows does not support `toggle` on a row with swipe actions. Only iOS, Android and macOS report it. Use explicit action buttons.".into()
                } else if handler.event == EventKind::Capture {
                    "On Windows put `capture` on a `canvas` with a Rust `surface` listed in app.json.".into()
                } else if handler.event == EventKind::Refresh {
                    REFRESH.into()
                } else if matches!(handler.event, EventKind::Focus | EventKind::Blur) {
                    FIELD_FOCUS.into()
                } else if matches!(handler.event, EventKind::Scrolldragstart | EventKind::Scrolldragend) {
                    format!("Windows does not deliver the event `{}` yet. Use `scroll` for movement and `scrollend` when it stops.", handler.event.name())
                } else if handler.event == EventKind::Accessibilityfocuschange {
                    "Windows does not deliver `accessibilityfocuschange`. Keep the controls on screen.".into()
                } else if matches!(handler.event, EventKind::Pinch | EventKind::Pinchrelease) {
                    format!("Windows does not deliver `{}` yet. Put buttons beside it that run the same action.", handler.event.name())
                } else {
                    format!("Windows does not deliver the event `{}` yet.", handler.event.name())
                },
                owner.map(|n| AdmissionSite::Node(NodesId(n as u32))),
            );
        }
    }
    // The plain program answers a press only inside the page.
    let commands = [
        PropId::MenuPlacement,
        PropId::Popovertarget,
        PropId::ContextPopover,
        PropId::Popover,
        PropId::AccessibilityKeyShortcuts,
        PropId::Interestfor,
    ];
    let mut bindings = plan.bindings.iter();
    // The plain program hears few typed characters and no window sizes or drops.
    let outer = [
        EventKind::Key,
        EventKind::Keycapture,
        EventKind::Keyup,
        EventKind::Resize,
        EventKind::Drop,
    ];
    let mut outside = plan.handlers.iter().any(|h| outer.contains(&h.event));
    outside |= cfg!(feature = "pull-refresh") && exact_core_link::plan_uses_refresh(plan);
    outside |= bindings.any(|b| commands.iter().any(|prop| b.is_prop(*prop)));
    outside |= plan.bindings.iter().any(|b| {
        let href = b.kind == BindingKind::Prop && b.id == PropId::Href as u16;
        let inside = |v: &Value| v.as_str().is_some_and(|s| s.starts_with('/'));
        let all = |values: Vec<Value>| values.iter().all(inside);
        href && !exact_core_plan::literal_values(plan, &b).is_some_and(all)
    });
    // The plain program runs one window.
    if exact_core_link::plan_opens_windows(plan, &["https://", "http://"]) {
        outside = true;
        if app.window.kind == crate::WindowKind::Overlay {
            report.refuse(OVERLAY.into(), None);
        }
    }
    let fields = plan.nodes.iter().any(|n| {
        n.node_type == NodeType::TextInput as u8 && !exact_core_plan::color_input(plan, &n)
    });
    #[cfg(feature = "share")]
    if share::previews(plan, app.preview_reads().next().is_some()) {
        report.refuse(share::PREVIEW.into(), None);
    }
    exact_core_plan::any_command(plan, |name, arity| {
        if name == "format"
            && !plan
                .nodes
                .iter()
                .any(|n| exact_core_plan::markdown_field(plan, &n).is_some())
        {
            report.refuse("Windows needs a `textarea` with `markup=\"markdown\"` for `format`. Add the field or remove the command.".into(), None);
        }
        if matches!(name, "setSelectionRange" | "setRangeText") && !fields {
            report.refuse(format!("Windows needs an `input` or `textarea` for `{name}`. Add the field or remove the command."), None);
        }
        let name = if exact_core_plan::clipboard_command(plan, name) {
            "copyText"
        } else {
            name
        };
        outside |= matches!(
            (name, arity),
            (
                "blur"
                    | "copyText"
                    | "hideWindow"
                    | "openURL"
                    | "saveFile"
                    | "showFile"
                    | "setScheme",
                _
            ) | ("close" | "focus", 0)
        ) || (name, arity) == KEYED;
        if name == "hideWindow" && !app.window.keep_running && !status {
            report.refuse(
                "hideWindow() requires a primary window with keepRunning or a status item. Set `\"keepRunning\": true` under `host.windows.window` in app.json, or put `-exact-menu=\"status\"` on a button, so that the person can bring the window back.".into(),
                None,
            );
        }
        #[cfg(feature = "share")]
        if name == "share" {
            outside = true;
            return false;
        }
        #[cfg(not(feature = "preview"))]
        if name == "showFile" {
            report.refuse(
                "Use the standard Windows runner for `showFile`.".into(),
                None,
            );
        }
        #[cfg(feature = "preview")]
        if name == "showFile" && app.preview_reads().next().is_none() {
            report.refuse(
                "`showFile` needs a read grant in app.json, such as `fs.read app:/data`.".into(),
                None,
            );
        }
        let grant = GRANTS.iter().find(|(command, _)| *command == name);
        if let Some((_, grant)) = grant.filter(|(_, g)| !app.grants.iter().any(|a| a == g)) {
            report.refuse(
                format!("`{name}` needs \"{grant}\" in the grants of app.json."),
                None,
            );
        }
        if matches!(name, "navigate" | "traverseHistory" | "stopLoading")
            && !exact_core_link::reader::web_pages(plan)
        {
            report.refuse(
                "`navigate`, `traverseHistory` and `stopLoading` move an `iframe` that shows a web page on Windows. This app has none. Give the `iframe` an address that starts with https:// as its first page.".into(),
                None,
            );
        }
        if name.starts_with(exact_plan::MOTION_THEN) {
            report.moves = true;
        } else if name.starts_with(exact_plan::SELECTION_THEN) {
            report.refuse("Remove `then=` from `setSelectionRange` on Windows. The field cannot report the result.".into(), None);
        } else if let Some(action) = exact_plan::command_result(name) {
            report.refuse(
                format!("Windows does not run `{action}` when a command names it in `then=` yet."),
                None,
            );
        } else if !COMMANDS.contains(&(name, arity))
            && !(cfg!(feature = "sounds") && exact_plan::SOUND_COMMANDS.contains(&name))
            && !(surfaces && matches!((name, arity), ("postMessage", 2) | ("captureScreenshot", 3)))
        {
            #[cfg(feature = "video")]
            if (name, arity) == SEEK {
                if !video {
                    report.refuse(
                        "Give `fastSeek` the id of a video in this app.".into(),
                        None,
                    );
                }
                return false;
            }
            let known = COMMANDS.iter().any(|(command, _)| *command == name);
            let message = match known {
                _ if matches!(name, "canOpenURL" | "openURL") => format!("Windows cannot report a result for `{name}`. Use `openURL(url)` with the web link."),
                true => format!("Windows does not run `{name}` with these arguments yet."),
                false if name == "captureScreenshot" => "Windows does not run the command `captureScreenshot` without a Rust surface. Give it the id of a `canvas` whose drawer is listed in `surfaces` in app.json.".into(),
                false => {
                    let repair = exact_core_plan::lists::repair_for(&format!("command.{name}"));
                    let repair = repair.map(|text| format!(" {text}.")).unwrap_or_default();
                    format!("Windows does not run the command `{name}` yet.{repair}")
                }
            };
            report.refuse(message, None);
        }
        false
    });
    report.popover_commands();
    if exact_core_plan::uses_show_picker(plan)
        && !exact_core_plan::picker_targets(
            plan,
            |plan, node| {
                use exact_core_plan::{color_input, file_input, node_bindings, popup_button};
                let unseen = |b: exact_plan::BindingsRow| {
                    b.is_style(StyleId::Display) && b.direct_text(plan) == Some("none")
                };
                file_input(plan, node)
                    || (color_input(plan, node) || popup_button(plan, node))
                        && !node_bindings(plan, node).any(unseen)
            },
            |_, _| false,
        )
    {
        report.refuse(PICKER.into(), None);
    }
    if let Some(refusal) = exact_core_plan::modes::refusal(plan) {
        report.refuse(refusal, None);
    }
    for resource in &plan.resources {
        let name = plan.str(resource.source);
        if name == "exactViewport"
            && plan
                .field_index(resource.ty, "prefersReducedResourceUsage")
                .is_some()
        {
            let repair = exact_core_plan::lists::RESOURCE_USAGE;
            report.refuse(format!("{repair}."), None);
        }
        if exact_plan::host_owned_source(name)
            && !(plan.type_(resource.ty).fields.len == 1
                && exact_core_plan::visible_rows(plan, &resource).is_some())
            && !(surfaces && name == "exactSurface")
            && ![
                "exactTime",
                "exactPage",
                "exactViewport",
                exact_plan::FRAMES,
            ]
            .contains(&name)
        {
            let mut message = if name == "exactGeometry" {
                "Windows supplies only `scroll.visibleKeys` in `exactGeometry`. Remove other fields from the geometry shape.".into()
            } else {
                format!("Windows does not supply `{name}()` yet.")
            };
            if exact_core_plan::geometry_tab_presentation(plan, &resource) {
                message.push_str(" Only UIKit and AppKit report `tabBarPlacement` and `isTabBarShowingSections`. Omit these fields and always show the page shortcuts.");
            }
            if exact_core_plan::geometry_tab_accessory(plan, &resource) {
                message.push_str(" Only UIKit reports `tabAccessoryEnvironment`. Omit this field and use an accessory layout that fits both placements.");
            }
            if exact_core_plan::geometry_size_classes(plan, &resource) {
                message.push_str(" Only iOS reports `horizontalSizeClass` and `verticalSizeClass`. Remove the geometry resource here or use the width and height of `exactViewport()` for window breakpoints.");
            }
            if let Some(repair) = exact_core_plan::lists::repair_for(&format!("resource.{name}")) {
                message.push_str(&format!(" {repair}."));
            }
            report.refuse(message, None);
        }
    }
    let framed = app.window.kind == crate::WindowKind::Framed;
    let frames = exact_core_link::reader::selected(plan);
    if frames && !framed {
        report.refuse(
            "An `iframe` needs a window with a frame on Windows. Remove `kind` from host.windows.window in app.json.".into(),
            None,
        );
    }
    let calls = exact_core_plan::has_app_sources(plan);
    #[cfg(feature = "modules")]
    let queries = app
        .providers
        .as_deref()
        .is_some_and(|id| id.starts_with("queries:"));
    #[cfg(not(feature = "modules"))]
    let queries = false;
    #[cfg(feature = "app-code")]
    let has_app_code = |name: &str| {
        app.app_code
            .as_ref()
            .is_some_and(|code| code.sources.iter().any(|s| s == name))
    };
    #[cfg(not(feature = "app-code"))]
    let has_app_code = |_: &str| false;
    for name in exact_core_plan::app_source_names(plan)
        .filter(|name| !app.script && !queries && !has_app_code(name))
    {
        report.refuse(
            format!(
                "Export `{name}` from app.ts. To answer it in Rust, build a Windows program with rust.module.package."
            ),
            None,
        );
    }
    crate::check_modules(plan, |message| report.refuse(message, None));
    if let Some(Err(message)) = app
        .local
        .as_ref()
        .map(|rows| rows.covers(plan, Default::default()))
    {
        report.refuse(format!("`local` under `host.windows`: {message}."), None);
    }
    if app.local.is_some() && !app.streams.is_empty() {
        report.refuse(
            "Sample rows cannot answer a stream. Remove `local` under `host.windows`, or remove event_streams.".into(),
            None,
        );
    }
    for resource in plan.resources.iter().filter(|_| app.local.is_none()) {
        let mut named = plan
            .fetches
            .iter()
            .filter(|r| plan.sources[r.source.0 as usize].name == resource.source);
        if named.any(|r| !matches!(plan.str(r.method), "GET" | "POST")) {
            let name = plan.str(resource.source);
            report.refuse(
                format!("Windows loads a page's data with GET, or with a POST that only reads. Change `{name}`, or send it from an action."),
                None,
            );
        }
    }
    for request in plan.fetches.iter().filter(|_| app.local.is_none()) {
        let (method, url) = (plan.str(request.method), plan.str(request.url));
        // A compile for Windows accepts this address only for a request that Windows never makes.
        if plan.str(request.origin) == Plan::SERVING_ORIGIN
            && plan.page_platform() == Some("windows")
        {
            continue;
        }
        if exact_linux_api::socket_message(&app.streams, plan, &request) {
            continue;
        }
        let headers = exact_linux_api::request_headers(plan, &request);
        let sent = match (method, plan.str(request.body)) {
            ("GET", "") => headers || exact_linux_api::sends_headers(&app.streams, plan, &request),
            ("POST" | "PATCH", "" | "json") => headers,
            _ => false,
        };
        if !sent || !exact_linux_api::declared_url(&app.streams, plan, &request) {
            if let Some(why) = exact_linux_api::invalid_socket_url(url) {
                report.refuse(format!("Windows cannot open `{url}`. {why}"), None);
                continue;
            }
            report.refuse(
                format!("Windows cannot send `{method} {url}` yet. It sends GET, and POST or PATCH with a JSON body, over HTTPS or numeric loopback HTTP. {}", exact_linux_api::HEADERS_REPAIR),
                None,
            );
        }
    }
    #[cfg(feature = "picture-cache")]
    if let Err(message) = app.check_picture_cache(plan) {
        report.refuse(message, None);
    }
    if let Err(message) = app.check_id(plan) {
        report.refuse(message, None);
    }
    if !app.start.is_empty() {
        let found = match plan.router {
            Some(_) => exact_core_route::canonical_url(plan, Some(&app.start)).is_ok(),
            None => app.start == "/",
        };
        if !found {
            let message = format!("The app has no page at its start_url, {:?}.", app.start);
            report.refuse(message, None);
        }
    }
    if !report.refusals.is_empty() {
        return Err(report.refusals);
    }
    // The engine's own checks cover expressions, sources and layout. Only the
    // standard program links data sources and the host's facts.
    const PLAIN: exact_core_plan::Links = exact_core_link::dynamic(StyleColumn::Neutral);
    let bare = exact_core_plan::Links {
        native: Some(&const { PLAIN.native.unwrap().with_windows_display(false) }),
        data: None,
        fetches: None,
        ..PLAIN.with_windows_events()
    };
    let supported = |admission: Result<_, String>| {
        admission.and_then(|a| exact_core_plan::require_supported::<{ u32::MAX }>(&a))
    };
    let drawn = |n: exact_plan::NodesRow| {
        [NodeType::Image as u8, NodeType::Svg as u8].contains(&n.node_type)
    };
    let art = plan.nodes.iter().any(drawn);
    let saved = plan.root_settings_required() || plan.has_kept_mutations();
    let controls = report.controls;
    // The plain program has no reader for font files.
    let fonts = !plan.faces.is_empty();
    let page = exact_core_plan::uses_text_selection(plan)
        || video
        || surfaces
        || !plan.fetches.is_empty()
        || fields
        || art
        || controls
        || frames
        || fonts
        || report.scales
        || report.moves
        || exact_core_plan::key_groups(plan)
        || plan
            .handlers
            .iter()
            .any(|h| h.event == EventKind::Contextmenu || plan.hover_pointer(&h))
        || exact_core_plan::backdrops::has_blur(plan);
    #[cfg(feature = "modules")]
    let page = page || !plan.modules.is_empty();
    let translated = plan.locales.len() > 1 && (!plan.texts.is_empty() || plan.format.is_some());
    // An app with the uniform renderer has a program of its own, built as the standard one.
    #[cfg(feature = "share")]
    let outside = outside || exact_core_plan::share_results_required(plan);
    let plain = framed && !page && !saved && !outside && !translated;
    let plain = plain && !app.window.keep_running && !app.uniform;
    if plain && supported(bare.admit_selected::<false>(plan)).is_ok() {
        return Ok(Runner::Plain);
    }
    const DESKTOP: exact_core_plan::Links = exact_core_link::dynamic_desktop(StyleColumn::Neutral);
    const NATIVE: exact_core_plan::native_tables::NativeTables = {
        let tables = DESKTOP.native.unwrap().with_windows_display(true);
        #[cfg(feature = "share")]
        let tables = tables.with_share_panel();
        #[cfg(feature = "sounds")]
        let tables = tables.with_sounds();
        tables
    };
    let native = match app.uniform {
        true => &const { NATIVE.with_uniform_renderer(true) },
        false => &const { NATIVE },
    };
    let links = exact_core_plan::Links {
        native: Some(native),
        styles: exact_linux_api::desktop_links().styles,
        columns: Some(
            &const {
                exact_core_plan::ColumnLink {
                    windows_cursor: true,
                    ..DESKTOP.columns.unwrap().with_visibility()
                }
            },
        ),
        ..DESKTOP
    }
    .with_windows_events()
    .with_clipboard_writer(true)
    .with_surface_errors(surfaces);
    #[cfg(feature = "video")]
    let links = match video {
        true => {
            const VIDEO: exact_core_plan::native_tables::NativeTables = NATIVE
                .with_video_parts()
                .with_video_cuts()
                .with_media_time(true)
                .with_media_seek(true)
                .with_media_rate(true)
                .with_media_volume(true);
            exact_core_plan::Links {
                native: Some(match app.uniform {
                    true => &const { VIDEO.with_uniform_renderer(true) },
                    false => &const { VIDEO },
                }),
                ..links
            }
        }
        false => links,
    };
    match supported(links.admit_selected::<true>(plan)) {
        #[cfg(feature = "video")]
        Ok(()) if video => Ok(Runner::Video),
        Ok(()) if exact_linux_api::sockets(&app.streams) => Ok(Runner::Sockets),
        Ok(()) if !app.streams.is_empty() => Ok(Runner::Streams),
        Ok(()) if frames => Ok(Runner::Web),
        #[cfg(all(feature = "script", feature = "app-code"))]
        Ok(()) if calls && app.script && app.app_code.as_ref().is_some_and(|c| c.http) => {
            Ok(Runner::ScriptAppCodeHttp)
        }
        #[cfg(all(feature = "script", feature = "app-code"))]
        Ok(()) if calls && app.script && app.app_code.is_some() => Ok(Runner::ScriptAppCode),
        #[cfg(feature = "app-code")]
        Ok(()) if calls && app.app_code.as_ref().is_some_and(|c| c.http) => Ok(Runner::AppCodeHttp),
        #[cfg(feature = "app-code")]
        Ok(()) if calls && app.app_code.is_some() => Ok(Runner::AppCode),
        Ok(()) if calls && app.script => Ok(Runner::Script),
        #[cfg(feature = "picture-cache")]
        Ok(()) if app.picture_cache.is_some() => Ok(Runner::PictureCache),
        #[cfg(feature = "sounds")]
        Ok(()) if exact_core_plan::sounds_required(plan) => Ok(Runner::Sounds),
        Ok(()) => Ok(Runner::Standard),
        Err(message) => {
            let mut found = Vec::new();
            let gaps = links.admit_with_sites(plan, |at, key| found.push((key.to_owned(), at)));
            found.retain(|(key, _)| gaps.as_ref().is_ok_and(|g| g.missing.contains_key(key)));
            let sites = found.into_iter().map(|(_, at)| at).collect();
            Err(vec![Refusal { message, sites }])
        }
    }
}
