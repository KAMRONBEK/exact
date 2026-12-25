//! What the packaged runner performs (LLP 1271.000 D3).
//!
//! These lists name what is accepted. A new style, property, event or command
//! is therefore refused until a change adds it here with its behaviour.
use crate::App;
use exact_core_plan::{
    native_tables::plan_uses_menu_placement, result_literals, AdmissionSite, BindingKey,
    StyleColumn,
};
use exact_kernel_style::{style::theme::typeface, StyleValue};
use exact_plan::{
    launch_set::is_readonly_graphql_document, BindingKind, BindingsRow, EventKind, FetchesRow,
    NodesId, NodesRow, Plan, StackMemberKind, Value,
};
use exact_schema::{NodeType, PropId, StyleId};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

/// The smallest prebuilt program that covers a plan (LLP 1271.000 D1).
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Runner {
    Plain,
    Standard,
    Script,
}

impl Runner {
    pub const ALL: [Self; 3] = [Self::Plain, Self::Standard, Self::Script];

    pub fn name(self) -> &'static str {
        match self {
            Self::Plain => "plain",
            Self::Standard => "standard",
            Self::Script => "script",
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

/// Layout, which the shared engine computes, and boxes, on any element.
const ANY: &[StyleId] = {
    use StyleId::*;
    &[
        Width,
        Height,
        MinWidth,
        MinHeight,
        MaxWidth,
        MaxHeight,
        AspectRatio,
        BoxSizing,
        PaddingTop,
        PaddingRight,
        PaddingBottom,
        PaddingLeft,
        PaddingInlineStart,
        PaddingInlineEnd,
        MarginTop,
        MarginRight,
        MarginBottom,
        MarginLeft,
        MarginInlineStart,
        MarginInlineEnd,
        Display,
        Direction,
        FlexDirection,
        FlexWrap,
        FlexGrow,
        FlexShrink,
        FlexBasis,
        JustifyContent,
        AlignItems,
        AlignSelf,
        RowGap,
        ColumnGap,
        GridTemplateColumns,
        GridTemplateRows,
        PositionType,
        Top,
        Right,
        Bottom,
        Left,
        InsetInlineStart,
        InsetInlineEnd,
        ZIndex,
        OverflowX,
        OverflowY,
        ScrollMarginTop,
        ScrollMarginRight,
        ScrollMarginBottom,
        ScrollMarginLeft,
        ScrollSnapAlign,
        BackgroundColor,
        Opacity,
        BorderWidthTop,
        BorderWidthRight,
        BorderWidthBottom,
        BorderWidthLeft,
        BorderStyleTop,
        BorderStyleRight,
        BorderStyleBottom,
        BorderStyleLeft,
        BorderColorTop,
        BorderColorRight,
        BorderColorBottom,
        BorderColorLeft,
        BorderRadiusTopLeft,
        BorderRadiusTopRight,
        BorderRadiusBottomLeft,
        BorderRadiusBottomRight,
        CornerShape,
        // Inherited, so any box can set them for the text inside it.
        FontFamily,
        FontSize,
        FontWeight,
        FontStyle,
        FontVariantNumeric,
        LetterSpacing,
        LineHeight,
        TextAlign,
        TextColor,
        WhiteSpace,
        OverflowWrap,
        // CSS leaves hyphenation to the platform's dictionaries. There are none here.
        Hyphens,
        ColorScheme,
        AccentColor,
        PointerEvents,
        // A window has no insets to keep clear of.
        SafeArea,
    ]
};

/// What only some elements draw.
const ONLY: &[(&[NodeType], &[StyleId])] = {
    use NodeType::*;
    &[
        (
            &[Text],
            &[
                StyleId::TextDecorationLine,
                StyleId::TextOverflow,
                StyleId::TextWrapStyle,
                StyleId::LineClamp,
            ],
        ),
        (
            &[ScrollView, List, View],
            &[
                StyleId::ScrollSnapType,
                StyleId::ScrollPaddingTop,
                StyleId::ScrollPaddingRight,
                StyleId::ScrollPaddingBottom,
                StyleId::ScrollPaddingLeft,
                StyleId::ScrollbarWidth,
            ],
        ),
        (&[Pressable, Control, TextInput], &[StyleId::Appearance]),
        (&[TextInput], &[StyleId::PlaceholderColor]),
        // A tint colours a symbol. It leaves a picture alone, as on the web.
        (&[Image], &[StyleId::ObjectFit, StyleId::TintColor]),
        (
            &[Svg],
            &[
                StyleId::Fill,
                StyleId::FillOpacity,
                StyleId::FillRule,
                StyleId::Stroke,
                StyleId::StrokeOpacity,
                StyleId::StrokeWidth,
                StyleId::StrokeLinecap,
                StyleId::StrokeLinejoin,
                StyleId::StrokeMiterlimit,
                StyleId::StrokeDasharray,
                StyleId::StrokeDashoffset,
            ],
        ),
    ]
};

/// Styles of which only these values are drawn.
const VALUES: &[(StyleId, &[&str])] = {
    use StyleId::*;
    const LINE: &[&str] = &["solid", "none"];
    &[
        (BorderStyleTop, LINE),
        (BorderStyleRight, LINE),
        (BorderStyleBottom, LINE),
        (BorderStyleLeft, LINE),
        // DirectWrite breaks a word only when it is wider than its line.
        (OverflowWrap, &["break-word", "anywhere"]),
        // A grouped list asks for the platform's corners, which are round here.
        (CornerShape, &["round", "squircle"]),
    ]
};

const PROPS: &[PropId] = {
    use PropId::*;
    &[
        Text,
        Type,
        Id,
        TestId,
        SemanticTag,
        Disabled,
        DisabledStyled,
        FontShorthand,
        Href,
        HeadTitle,
        Value,
        AccessibilityLabel,
        AccessibilityRole,
        AccessibilityHeadingLevel,
        AccessibilityElementsHidden,
        AccessibilityChecked,
        Checked,
        Min,
        Max,
        Step,
        AccessibilitySelected,
        AccessibilityExpanded,
        AccessibilityPressed,
        AccessibilityBusy,
        AccessibilityControls,
        NavigationKey,
        NavigationBack,
        NavigationBar,
        NavigationScroll,
        Virtualized,
        ListRows,
        ListItemKey,
        EstimatedItemHeight,
        ReachMargin,
        Command,
        Commandfor,
        Closedby,
        // The compiler groups an alert this way. Its boxes are drawn as they are.
        AlertPart,
        Destructive,
        TextReservation,
        // The compiler writes a grouped list's look as styles.
        ListStyle,
        GroupedAction,
        GroupedRowSeparator,
        // Windows adds none of these items or keys, but an icon's menu reads `status-quit`.
        MenuRemove,
        MenuKeys,
        // These describe a phone's surroundings and have no effect in a window.
        ViewportFit,
        KeyboardDismissMode,
    ]
};

/// What only a text field reads.
const FIELD: &[PropId] = {
    use PropId::*;
    &[
        Placeholder,
        InputMode,
        EnterKeyHint,
        Autocapitalize,
        Autocomplete,
        Autocorrect,
        Spellcheck,
        Editable,
        Maxlength,
        Autofocus,
        AccessibilityInvalid,
    ]
};

const NODES: &[NodeType] = {
    use NodeType::*;
    &[
        View, Text, List, ScrollView, Pressable, Control, TextInput, Head, Image, Svg,
    ]
};

/// What only an image or a drawing reads.
const IMAGE: &[PropId] = &[PropId::ImageSource, PropId::Loading];
const VECTOR: &[PropId] = &[PropId::ViewBox, PropId::PreserveAspectRatio];

/// What a button outside the page and its menu read (LLP 1271.005 D7 and D8).
const STATUS: &[PropId] = {
    use PropId::*;
    &[
        MenuPlacement,
        Title,
        Popovertarget,
        Popovertargetaction,
        Popover,
    ]
};

/// The control types that the host draws and operates.
const CONTROLS: &[&str] = &[
    "button", "submit", "progress", "checkbox", "switch", "range", "select",
];

/// The single-line fields. Each edits plain text and differs in its keyboard.
const FIELDS: &[&str] = &[
    "text", "search", "email", "tel", "url", "number", "password",
];

const EVENTS: &[EventKind] = {
    use EventKind::*;
    &[
        Press, Navigate, Reachend, Hover, Input, Change, Submit, Load, Error, Close, Cancel,
    ]
};

const COMMANDS: &[(&str, u64)] = &[
    ("focus", 0),
    ("focus", 1),
    ("preventDefault", 0),
    ("scrollIntoView", 4),
    ("showModal", 1),
    ("close", 0),
    ("close", 1),
    ("hideWindow", 0),
    ("blur", 0),
    ("copyText", 1),
    ("openURL", 1),
    ("saveFile", 4),
    ("setScheme", 1),
];

/// The commands that app.json must allow.
const GRANTS: &[(&str, &str)] = &[
    ("copyText", "clipboard.write"),
    ("saveFile", "fs.write doc:/"),
];

/// Each rule for the standard program that no list above holds. A program built
/// before the rule then has another digest.
const STANDARD: &[&str] = &["translated", "menu bar", "shortcuts"];

/// The engine compares the plan's own schema digest when it admits the plan.
pub(crate) fn digest() -> String {
    let lists =
        format!("{ANY:?}{ONLY:?}{VALUES:?}{PROPS:?}{FIELD:?}{IMAGE:?}{VECTOR:?}{STATUS:?}{NODES:?}{CONTROLS:?}{FIELDS:?}{EVENTS:?}{COMMANDS:?}{GRANTS:?}{STANDARD:?}");
    Sha256::digest(lists)[..8]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

struct Report<'a> {
    plan: &'a Plan,
    refusals: Vec<Refusal>,
    /// The page has a control that the plain program does not draw.
    controls: bool,
    head: bool,
    /// The menus that buttons in the notification area open.
    menus: BTreeSet<&'a str>,
}

/// The literal text of a node's property.
fn literal<'a>(plan: &'a Plan, node: &NodesRow, prop: PropId) -> Option<&'a str> {
    let mut bindings = node.bindings.iter().map(|id| plan.binding(id));
    let found = bindings.find(|b| b.is_prop(prop))?;
    found.direct_text(plan).map(str::trim)
}

fn placed(plan: &Plan, node: &NodesRow) -> bool {
    literal(plan, node, PropId::MenuPlacement) == Some("status")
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

    fn node(&mut self, id: NodesId, node: &NodesRow) {
        let site = AdmissionSite::Node(id);
        let Some(kind) = NodeType::from_wire(node.node_type) else {
            return self.refuse("Windows does not know this element.".into(), Some(site));
        };
        // The vector compiler checks a drawing's parts and paint.
        if kind.is_svg_element() {
            return;
        }
        if !NODES.contains(&kind) {
            let name = kind.name();
            return self.refuse(format!("Windows does not show `{name}` yet."), Some(site));
        }
        if kind == NodeType::Head {
            let first = !std::mem::replace(&mut self.head, true);
            if !first || !exact_core_plan::permanent_title(self.plan, node) {
                self.refuse(HEAD.into(), Some(site));
            }
        }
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
        for index in node.bindings.iter() {
            let binding = self.plan.binding(index);
            // The painter shows a field's text on one line.
            if kind == NodeType::TextInput
                && (binding.kind, binding.id) == (BindingKind::Prop, PropId::SemanticTag as u16)
            {
                let tags = exact_core_plan::literal_values(self.plan, &binding);
                if tags.is_none_or(|all| all.iter().any(|v| v.as_str() == Some("textarea"))) {
                    self.refuse("Windows does not show `textarea` yet.".into(), Some(site));
                }
            }
            let site = AdmissionSite::NodeBinding(id, index);
            match STATUS.iter().find(|p| binding.is_prop(**p)) {
                Some(prop) => self.status(node, *prop, site),
                None => self.binding(kind, &binding, site),
            }
        }
    }

    fn status(&mut self, node: &NodesRow, prop: PropId, site: AdmissionSite) {
        let text = |prop| literal(self.plan, node, prop);
        let opens = |prop| text(prop).is_some_and(|id| self.menus.contains(id));
        let button = placed(self.plan, node);
        let (done, message) = match prop {
            // The compiler accepts only a literal place that a system can have.
            PropId::MenuPlacement => return,
            PropId::Title => (button, TITLE),
            PropId::Popover => (
                opens(PropId::Id)
                    && text(prop) == Some("auto")
                    && text(PropId::AccessibilityRole) == Some("menu"),
                POPOVER,
            ),
            // A row of the menu closes it.
            _ => (
                opens(PropId::Popovertarget)
                    && button != (text(PropId::Popovertargetaction) == Some("hide")),
                POPOVER,
            ),
        };
        if !done {
            self.refuse(message.into(), Some(site));
        }
    }

    fn binding(&mut self, on: NodeType, b: &BindingsRow, site: AdmissionSite) {
        match b.kind {
            BindingKind::Style => match StyleId::from_bit(b.id.into()) {
                Some(style) => self.style(on, style, b, site),
                None => self.refuse("Windows does not know this style.".into(), Some(site)),
            },
            BindingKind::Prop => match PropId::from_wire(b.id) {
                Some(_) if exact_core_plan::presentation::swipe_group(self.plan, b).is_some() => {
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
                Some(prop) if PROPS.contains(&prop) => (),
                Some(prop) if on == NodeType::TextInput && FIELD.contains(&prop) => (),
                Some(prop) if on == NodeType::Image && IMAGE.contains(&prop) => (),
                Some(prop) if on == NodeType::Svg && VECTOR.contains(&prop) => (),
                Some(prop) => self.refuse(
                    match prop.widget_aria() {
                        Some(attr) => {
                            format!(
                                "Windows does not support `{}`. Remove it for Windows.",
                                attr.name
                            )
                        }
                        None => format!("Windows does not support the property {prop:?} yet."),
                    },
                    Some(site),
                ),
                None => self.refuse("Windows does not know this property.".into(), Some(site)),
            },
        }
    }

    fn style(&mut self, on: NodeType, style: StyleId, b: &BindingsRow, site: AdmissionSite) {
        let name = css(style);
        let drawn = |(nodes, styles): &(&[NodeType], &[StyleId])| {
            styles.contains(&style).then(|| nodes.contains(&on))
        };
        match ONLY.iter().find_map(drawn) {
            None if !ANY.contains(&style) => {
                let mut message = format!("Windows does not draw the style `{name}` yet.");
                if matches!(style, StyleId::Rotate | StyleId::RotateAxis) {
                    message.push_str(" Remove `rotate` from the Windows entry.");
                }
                return self.refuse(message, Some(site));
            }
            Some(false) => {
                let message = format!("Windows does not draw `{name}` on this element.");
                return self.refuse(message, Some(site));
            }
            _ => (),
        }
        if style == StyleId::FontFamily {
            // A name the page computes can be any installed font.
            let values = result_literals(self.plan, b.expr);
            if !values.is_some_and(|all| all.iter().all(|v| draws_family(self.plan, v))) {
                self.refuse(FONT.into(), Some(site));
            }
        }
        // Only a scroll view or a list moves its content.
        let scrolls = matches!(on, NodeType::ScrollView | NodeType::List);
        if matches!(style, StyleId::OverflowX | StyleId::OverflowY) && !scrolls {
            let still = |v: &Value| matches!(v.as_str(), Some("visible" | "hidden" | "clip"));
            let values = exact_core_plan::literal_values(self.plan, b);
            if !values.is_some_and(|all| all.iter().all(still)) {
                self.refuse(OVERFLOW.into(), Some(site));
            }
            return;
        }
        let Some((_, allowed)) = VALUES.iter().find(|(id, _)| *id == style) else {
            return;
        };
        let values = exact_core_plan::literal_values(self.plan, b);
        // The compiler names a grouped list's look, and the theme draws it.
        let drawn = |v: &str| allowed.contains(&v) || v.starts_with("-exact-grouped-card-");
        if !values.is_some_and(|all| all.iter().all(|v| v.as_str().is_some_and(drawn))) {
            let allowed = allowed.join("`, `");
            self.refuse(
                format!("Windows draws `{name}` only as a literal `{allowed}`."),
                Some(site),
            );
        }
    }
}

fn css(style: StyleId) -> String {
    let mut out = String::new();
    for ch in format!("{style:?}").chars() {
        if ch.is_ascii_uppercase() && !out.is_empty() {
            out.push('-');
        }
        out.push(ch.to_ascii_lowercase());
    }
    out
}

/// Whether a `font-family` value is drawn in the font it asks for. A literal is a stack of the
/// plan (LLP 1019 D1). One read through a derive is still the text that was written.
fn draws_family(plan: &Plan, value: &Value) -> bool {
    use StackMemberKind::{SansSerif, SystemUi, UiRounded, UiSansSerif};
    // The plan starts with one stack for each generic family. The painter draws every other
    // stack in the system font.
    let system = |kind| matches!(kind, SystemUi | UiSansSerif | SansSerif | UiRounded);
    let drawn = |id: usize| {
        let stack = plan.stacks.get(id);
        let first = stack.and_then(|stack| stack.members.iter().next());
        id < 8 || first.is_some_and(|id| system(plan.stack_member(id).kind))
    };
    if let Value::Number(n) = value {
        return drawn(*n as usize);
    }
    // No value and a CSS-wide word both leave the default font.
    let Some(text) = value.as_str().map(str::trim) else {
        return true;
    };
    // A design's token of kind 6 is a family. One of kind 5 is a `font` that can name one.
    let mut theme = plan.theme.iter();
    let token = theme.find(|row| matches!(row.kind, 5 | 6) && plan.str(row.name) == text);
    let family = match token {
        Some(row) if row.kind == 5 => typeface::parts(plan.str(row.value)).and_then(|p| p.family),
        Some(row) => Some(plan.str(row.value)),
        None => Some(text),
    };
    let word = |word: &&str| text.eq_ignore_ascii_case(word);
    StyleValue::text_unsets(text, StyleId::FontFamily)
        || ["initial", "revert", "revert-layer"].iter().any(word)
        || family
            .and_then(|family| exact_core_link::font_stack(plan, family.trim()))
            .is_some_and(|id| drawn(id.into()))
}

const FONT: &str =
    "Windows draws the generic font families, such as `sans-serif`, `serif` and `monospace`. Write one of them, or a list in `font-family` itself that starts with `system-ui` or `sans-serif`.";

const HEAD: &str =
    "Windows shows the title of one `head`, directly under the root view and outside any `if`.";

const CHORD: &str =
    "Windows does not give an app these keys. Write `Mod` in place of `Meta` in `aria-keyshortcuts`, use `Alt` only with an arrow key and leave F10 out.";

const TITLE: &str =
    "Windows shows a `title` only for a button with `-exact-menu=\"status\"`. Use `aria-label` to name an element.";

const POPOVER: &str =
    "Windows opens a popover only as the menu of a button with `-exact-menu=\"status\"`. Give it an `id`, `popover=\"auto\"` and `role=\"menu\"`, name it in the button's `popovertarget`, and write `popovertarget` and `popovertargetaction=\"hide\"` on each row.";

const OVERFLOW: &str =
    "Windows scrolls only a `scroll` or a list. Use one in place of `overflow` on this element.";

/// What stops a box from becoming a scroll view, for the compiler's search.
pub fn scrolling(plan: &Plan, app: &App) -> Vec<String> {
    let refusals = admit(plan, app).err().unwrap_or_default();
    let messages = refusals.into_iter().map(|r| r.message);
    messages.filter(|m| m != OVERFLOW).collect()
}

/// Choose the program for a plan, or name everything that it cannot perform.
pub fn admit(plan: &Plan, app: &App) -> Result<Runner, Vec<Refusal>> {
    let mut report = Report {
        plan,
        refusals: Vec::new(),
        controls: false,
        head: false,
        menus: plan
            .nodes
            .iter()
            .filter(|n| placed(plan, n))
            .filter_map(|n| literal(plan, &n, PropId::Popovertarget))
            .collect(),
    };
    let status = plan_uses_menu_placement(plan, "status");
    for (index, node) in plan.nodes.iter().enumerate() {
        report.node(NodesId(index as u32), &node);
    }
    for id in exact_core_plan::select_mounts(plan).collect::<BTreeSet<_>>() {
        report.refuse(
            "Windows does not support changing options in a select (select.options). Use fixed options or put a button for each choice in a column.".into(),
            Some(AdmissionSite::Node(id)),
        );
    }
    for (index, handler) in plan.handlers.iter().enumerate() {
        if !EVENTS.contains(&handler.event) {
            let owner = plan
                .nodes
                .iter()
                .position(|n| n.handlers.iter().any(|id| id.0 == index as u32));
            report.refuse(
                format!(
                    "Windows does not deliver the event {:?} yet.",
                    handler.event
                ),
                owner.map(|n| AdmissionSite::Node(NodesId(n as u32))),
            );
        }
    }
    // The plain program answers a press only inside the page.
    let commands = [PropId::MenuPlacement, PropId::AccessibilityKeyShortcuts];
    let mut bindings = plan.bindings.iter();
    let mut outside = bindings.any(|b| commands.iter().any(|prop| b.is_prop(*prop)));
    outside |= plan.bindings.iter().any(|b| {
        let href = b.kind == BindingKind::Prop && b.id == PropId::Href as u16;
        let inside = |v: &Value| v.as_str().is_some_and(|s| s.starts_with('/'));
        let all = |values: Vec<Value>| values.iter().all(inside);
        href && !exact_core_plan::literal_values(plan, &b).is_some_and(all)
    });
    exact_core_plan::any_command(plan, |name, arity| {
        outside |= matches!(
            (name, arity),
            (
                "blur" | "copyText" | "hideWindow" | "openURL" | "saveFile" | "setScheme",
                _
            ) | ("close" | "focus", 0)
        );
        if name == "hideWindow" && !app.window.keep_running && !status {
            report.refuse(
                "hideWindow() requires a primary window with keepRunning or a status item. Set `\"keepRunning\": true` under `host.windows.window` in app.json, or put `-exact-menu=\"status\"` on a button, so that the person can bring the window back.".into(),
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
        if !COMMANDS.contains(&(name, arity)) {
            let known = COMMANDS.iter().any(|(command, _)| *command == name);
            let message = match known {
                true => format!("Windows does not run `{name}` with these arguments yet."),
                false => exact_core_plan::locale_repair(&format!("command.{name}"))
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("Windows does not run the command `{name}` yet.")),
            };
            report.refuse(message, None);
        }
        false
    });
    for resource in &plan.resources {
        let name = plan.str(resource.source);
        if exact_plan::host_owned_source(name)
            && !["exactTime", "exactPage", "exactViewport"].contains(&name)
        {
            report.refuse(format!("Windows does not supply `{name}()` yet."), None);
        }
    }
    let calls = exact_core_plan::has_app_sources(plan);
    for name in exact_core_plan::app_source_names(plan).filter(|_| !app.script) {
        report.refuse(
            format!(
                "Export `{name}` from app.ts. Windows runs app functions written in TypeScript."
            ),
            None,
        );
    }
    #[cfg(feature = "modules")]
    for row in plan.modules.iter() {
        let package = plan.str(row.package);
        if !package.starts_with("local/") {
            let message = format!("Windows does not have the native package `{package}` yet.");
            report.refuse(message, None);
        } else if row.live {
            let message =
                format!("Windows does not run a stream or published value of `{package}` yet.");
            report.refuse(message, None);
        }
    }
    #[cfg(not(feature = "modules"))]
    if !plan.modules.is_empty() {
        report.refuse(
            "Windows apps cannot include native modules yet.".into(),
            None,
        );
    }
    if let Some(Err(message)) = app
        .local
        .as_ref()
        .map(|rows| rows.covers(plan, Default::default()))
    {
        report.refuse(format!("`local` under `host.windows`: {message}."), None);
    }
    for resource in plan.resources.iter().filter(|_| app.local.is_none()) {
        let mut named = plan
            .fetches
            .iter()
            .filter(|r| plan.sources[r.source.0 as usize].name == resource.source);
        // The one other request the carrier sends for a page is a GraphQL document
        // that only reads. The build has to see each document that can be sent.
        let reads = |r: &FetchesRow| {
            let mut names = plan.fetch_parts(r.params).map(|(name, _)| name);
            let at = names.position(|name| name == "query");
            let argument = at.and_then(|at| resource.args.iter().nth(at));
            let documents = argument.and_then(|a| result_literals(plan, plan.arg(a).expr));
            let read = |v: &Value| v.as_str().is_some_and(is_readonly_graphql_document);
            (plan.str(r.method), plan.str(r.body)) == ("POST", "json")
                && documents.is_some_and(|all| all.iter().all(read))
        };
        if named.any(|r| plan.str(r.method) != "GET" && !reads(r)) {
            let name = plan.str(resource.source);
            report.refuse(
                format!("Windows loads a page's data with GET, or with POST and a literal GraphQL query. Change `{name}`, or send it from an action."),
                None,
            );
        }
    }
    for request in plan.fetches.iter().filter(|_| app.local.is_none()) {
        let (method, url) = (plan.str(request.method), plan.str(request.url));
        let sent = match (method, plan.str(request.body)) {
            ("GET", "") => request.headers.is_empty(),
            ("POST" | "PATCH", "" | "json") => request.headers.is_empty(),
            _ => false,
        };
        if !sent
            || plan.str(request.origin) == Plan::SERVING_ORIGIN
            || !exact_linux_api::read_url(url)
        {
            report.refuse(
                format!("Windows cannot send `{method} {url}` yet. It sends GET, and POST or PATCH with a JSON body, over HTTPS or numeric loopback HTTP."),
                None,
            );
        }
    }
    if app.id == crate::package::UNNAMED && crate::keeps(app, plan) {
        report.refuse(
            "Set app.id in app.json, so that what this app saves is its own.".into(),
            None,
        );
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
    let links = exact_core_link::dynamic(StyleColumn::Neutral);
    let bare = exact_core_plan::Links {
        data: None,
        fetches: None,
        ..links
    };
    let supported = |admission: Result<_, String>| {
        admission.and_then(|a| exact_core_plan::require_supported::<{ u32::MAX }>(&a))
    };
    let fields = plan
        .nodes
        .iter()
        .any(|n| n.node_type == NodeType::TextInput as u8);
    let drawn = |n: exact_plan::NodesRow| {
        [NodeType::Image as u8, NodeType::Svg as u8].contains(&n.node_type)
    };
    let art = plan.nodes.iter().any(drawn);
    let saved = plan.root_settings_required();
    let controls = report.controls;
    let page = !plan.fetches.is_empty() || fields || art || controls;
    #[cfg(feature = "modules")]
    let page = page || !plan.modules.is_empty();
    let translated = plan.locales.len() > 1 && (!plan.texts.is_empty() || plan.format.is_some());
    let plain = !page && !saved && !outside && !translated && !app.window.keep_running;
    if plain && supported(bare.admit_selected::<false>(plan)).is_ok() {
        return Ok(Runner::Plain);
    }
    let links = exact_core_link::dynamic_desktop(StyleColumn::Neutral).with_clipboard_writer(true);
    match supported(links.admit_selected::<true>(plan)) {
        Ok(()) if calls => Ok(Runner::Script),
        Ok(()) => Ok(Runner::Standard),
        Err(message) => {
            report.refuse(message, None);
            Err(report.refusals)
        }
    }
}
