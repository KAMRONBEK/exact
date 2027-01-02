//! `data-*` (@ref LLP 1075.003 §3.3): the app's own words on any element,
//! as HTML's custom data attributes. A node's words lower to one `dataset`
//! row — keys sorted, values strings — through the `NativeProps` opcode
//! (LLP 1024 §9), so a new word never touches the schema or the tag table.
//! On the web they are real attributes (`el.dataset`); a native hatch reads
//! a route's (LLP 1075.003 §3.2). A word names the app's meaning, not a
//! platform property, and never makes a view (§1.2). The app declares its
//! words in `app.json` (`"data"`), and the bake refuses one it lacks.

use crate::{err, LowerError, Lowerer};
use contract_syntax::{Attr, Expr, File, Node, Span};
use contract_types::{Scope, Ty};
use exact_kernel_style::{PropId, StyleValue};
use exact_plan::asm::Asm;
use exact_plan::BindingsRow;

/// Words the web targets write as `data-<word>` on their elements:
/// explicit DOM markers and props without a DOM name, whose fallback is
/// `data-<the prop's name, lowercased>`. `host/web`'s element tests and
/// `host/web-js`'s row tests check the names their Rust writers emit; the
/// markers the JS glue writes (`agent.js`, `modes.js`, `gpu-refusal.js`)
/// and the render host's `audio-session` are kept here by hand.
const HOST_WORDS: [&str; 126] = [
    "accept",
    "accessibilitybusy",
    "accessibilitydisabled",
    "accessibilitymodal",
    "accessibilityvaluetext",
    "action",
    "activate",
    "agent-part",
    "agent-view",
    "alertpart",
    "app-poster",
    "app-src",
    "atom-faces",
    "atom-styles",
    "atomfaces",
    "atoms",
    "atomstyles",
    "audio-session",
    "autofocus",
    "bitmapheight",
    "bitmapwidth",
    "boot",
    "boot-ms",
    "button-style",
    "carry-type",
    "color-space",
    "color-type",
    "colorspace",
    "colortype",
    "context-preview",
    "dataset",
    "decorations",
    "decoration-styles",
    "decorationstyles",
    "defaultsurface",
    "disabledstyled",
    "depth",
    "destructive",
    "digest",
    "done",
    "error",
    "estimateditemheight",
    "estimateditemwidth",
    "exiting",
    "fetchpriority",
    "flow-fragment",
    "flow-hold",
    "focusable",
    "fontshorthand",
    "frame-callback-ms",
    "gpu-input",
    "gpu-ms",
    "gpu-refusal",
    "groupedrowseparator",
    "hatch",
    "headcanonical",
    "headdescription",
    "headedited",
    "headimage",
    "headrobots",
    "headstatus",
    "headtitle",
    "heightdragfor",
    "hyphen",
    "initialitemcount",
    "intersectmargin",
    "keepmounted",
    "keyboarddismissmode",
    "listitemkey",
    "listrows",
    "liststyle",
    "loading",
    "module",
    "module-ready",
    "multiple",
    "native",
    "nativeid",
    "nativeviewmodulename",
    "nativeviewprops",
    "navigationbar",
    "navigationdetent",
    "navigationgrabber",
    "navigationhistory",
    "navigationinitialdetent",
    "navigationscroll",
    "num",
    "paragraph-dirs",
    "pressed",
    "quote",
    "reachmargin",
    "refreshing",
    "reorderfor",
    "reordergroup",
    "returnpresses",
    "scroll",
    "scrolldocument",
    "scrolllocked",
    "scrollrestoration",
    "scrollstart",
    "selectable",
    "seq",
    "shared-element",
    "showsscrollindicator",
    "site",
    "surface",
    "svgrelativefontweight",
    "symbol-fill",
    "symbol-path",
    "symboleffectvalue",
    "testid",
    "time-end",
    "time-format",
    "time-reservation",
    "time-shown",
    "time-start",
    "toolbarplacement",
    "transformdragfor",
    "view",
    "virtualized",
    "wasm",
    "wrap-flow",
    "x-accent",
    "x-b",
    "x-modes",
    "x-pin",
    "x-scrub",
];

/// The word of a `data-` attribute, or `None` for any other name.
pub fn word(name: &str) -> Option<&str> {
    name.strip_prefix("data-")
}

/// A declaration on a built-in element, excluding registered style rows.
pub fn custom(tag: &str, name: &str) -> bool {
    name.starts_with("--") && !crate::tags::style(name) && !crate::native::is_module_tag(tag)
}

pub(crate) fn authored(tag: &str, name: &str) -> bool {
    word(name).is_some() || custom(tag, name)
}

/// The web publisher also checks keys before writing a declaration into HTML.
pub fn custom_name(name: &str) -> Result<(), String> {
    if name.starts_with("--exact-")
        || name.starts_with("--x-")
        || matches!(
            name,
            "--route-width"
                | "--sheet-width"
                | "--sheet-height"
                | "--sheet-side"
                | "--sheet-end"
                | "--sheet-clear"
        )
    {
        return Err(format!(
            "`{name}` is reserved for Exact. Choose a different name, such as `--slider-progress`"
        ));
    }
    if !name.strip_prefix("--").is_some_and(|tail| {
        !tail.is_empty()
            && tail
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    }) {
        return Err(format!(
            "Use `--` followed by lowercase letters, digits or hyphens for `{name}`"
        ));
    }
    Ok(())
}

/// The appended semicolon must be the first top-level terminator. An open
/// string, block, escape or comment would consume it, including at EOF.
pub fn custom_value(text: &str) -> bool {
    use cssparser::{Parser, ParserInput, Token::*};
    if text.contains(['<', '\0']) {
        return false;
    }
    let terminated = format!("{text};");
    let mut input = ParserInput::new(&terminated);
    // Read one token at a time so the parser cannot skip an entire block
    // and hide a mismatched delimiter inside it.
    let mut closes = Vec::new();
    loop {
        let mut parser = Parser::new(&mut input);
        let Ok(token) = parser.next_including_whitespace_and_comments() else {
            return false;
        };
        match token {
            Function(_) | ParenthesisBlock => closes.push(')'),
            SquareBracketBlock => closes.push(']'),
            CurlyBracketBlock => closes.push('}'),
            CloseParenthesis if closes.pop() == Some(')') => {}
            CloseSquareBracket if closes.pop() == Some(']') => {}
            CloseCurlyBracket if closes.pop() == Some('}') => {}
            Semicolon if closes.is_empty() => {
                return parser.position().byte_index() == terminated.len();
            }
            Delim('!') if closes.is_empty() => return false,
            t if t.is_parse_error() => return false,
            _ => {}
        }
        if closes.len() > 64 {
            return false;
        }
    }
}

fn custom_type_error(name: &str) -> String {
    format!(
        "`{name}` takes a string, number or option of either. Convert a bool with `value ? 1 : 0`"
    )
}

fn check_custom_literals(name: &str, value: &Expr) -> Result<(), String> {
    match value {
        Expr::Ternary(_, a, b, _) | Expr::Match { some: a, none: b, .. } => {
            check_custom_literals(name, a)?;
            check_custom_literals(name, b)
        }
        Expr::EnumMatch { arms, .. } => arms.iter().try_for_each(|arm| check_custom_literals(name, &arm.body)),
        Expr::Let { body, .. } | Expr::Some(body, _) | Expr::Typed(body, ..) => {
            check_custom_literals(name, body)
        }
        Expr::Bool(..) => Err(custom_type_error(name)),
        _ if crate::values::constant_text(value).is_some_and(|text| !custom_value(&text)) => {
            Err(format!("Give `{name}` one CSS value. Close quotes and brackets, nest at most 64 levels, omit `<` and keep `;`, `}}` and `!` out of the top level"))
        }
        _ => Ok(()),
    }
}

/// HTML's lowercase spelling of a custom data attribute's name:
/// `[a-z][a-z0-9]*` words joined by `-` (the lexer joins a `-` only to a
/// following letter).
pub fn is_word(word: &str) -> bool {
    !word.is_empty()
        && word.split('-').all(|w| {
            let mut chars = w.chars();
            chars.next().is_some_and(|c| c.is_ascii_lowercase())
                && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        })
}

/// Whether a host already writes `data-<word>`: one of `HOST_WORDS`, or
/// `exact`, `bitmap` or `symbol` and anything under them.
pub fn reserved(word: &str) -> bool {
    let under = |prefix: &str| word == prefix || word.starts_with(&format!("{prefix}-"));
    HOST_WORDS.contains(&word) || under("exact") || under("bitmap") || under("symbol")
}

/// Check names and literal values even in an unused component.
pub(crate) fn refused(a: &Attr) -> Option<LowerError> {
    if a.name.starts_with("--") {
        let name = &a.name;
        let message = custom_name(name)
            .and_then(|()| check_custom_literals(name, &a.value))
            .err()?;
        return Some(LowerError {
            id: "lower-attr-value",
            message,
            span: a.span,
        });
    }
    let w = word(&a.name)?;
    let message = if !is_word(w) {
        format!(
            "`{}` is not a data attribute name: `data-` then lowercase words of letters and digits joined by `-`",
            a.name
        )
    } else if reserved(w) {
        format!(
            "`{}` is written by the web host on its own elements; give the app's word another name",
            a.name
        )
    } else {
        return None;
    };
    Some(LowerError {
        id: "lower-data-word",
        message,
        span: a.span,
    })
}

/// Every `data-` word the file's views use, with where: the driver checks
/// them against the app's declared words (`bake-undeclared-data`).
pub fn data_words(file: &File) -> Vec<(String, Span)> {
    attr_words(file, |a| word(&a.name).map(str::to_owned))
}

/// Every `hatch` word the file's views use, with where (LLP 1075.003.000
/// Q1): the driver checks them against `app.json` `hatches`
/// (`bake-undeclared-hatch`). Only a literal is a word; lowering refuses the
/// rest.
pub fn hatch_words(file: &File) -> Vec<(String, Span)> {
    attr_words(file, |a| match &a.value {
        Expr::Str(w, _) if a.name == "hatch" => Some(w.clone()),
        _ => None,
    })
}

fn attr_words(file: &File, pick: impl Fn(&Attr) -> Option<String> + Copy) -> Vec<(String, Span)> {
    fn walk(
        nodes: &[Node],
        out: &mut Vec<(String, Span)>,
        pick: impl Fn(&Attr) -> Option<String> + Copy,
    ) {
        for n in nodes {
            match n {
                Node::Element {
                    attrs, children, ..
                } => {
                    out.extend(attrs.iter().filter_map(|a| pick(a).map(|w| (w, a.span))));
                    walk(children, out, pick);
                }
                node => {
                    for list in node.child_lists() {
                        walk(list, out, pick);
                    }
                }
            }
        }
    }
    let mut out = Vec::new();
    for c in &file.components {
        walk(&c.view, &mut out, pick);
    }
    out
}

/// A `hatch` the lowering refuses (LLP 1075.003.000 §3.1): on a module tag,
/// whose instance is already the module's; anything but a literal, since a
/// node hatched at run time would need its view made mid-row; a value that is
/// not a word.
fn hatch_refusal(tag: &str, a: &Attr) -> Option<LowerError> {
    let refused = |id: &'static str, message: String| err::<()>(id, message, a.span).err();
    if crate::is_module_tag(tag) {
        return refused(
            "lower-hatch-module",
            format!("`{tag}` is a module view, already the module's own: it takes no `hatch`"),
        );
    }
    match &a.value {
        Expr::Str(w, _) if is_word(w) => None,
        Expr::Str(w, _) => refused(
            "lower-hatch-word",
            format!("`hatch=\"{w}\"` is not a word: lowercase words of letters and digits joined by `-`"),
        ),
        _ => refused(
            "lower-hatch-value",
            "`hatch` takes a literal word, never a binding: the build decides which nodes leave the fast path".to_owned(),
        ),
    }
}

fn gesture_refusal(tag: &str, a: &Attr) -> Option<LowerError> {
    if tag == "head" {
        return Some(LowerError {
            id: "lower-attr-tag",
            message: "`head` takes no `gesture` declaration".into(),
            span: a.span,
        });
    }
    gesture_error(&a.value, false).map(|e| LowerError {
        id: "lower-gesture-spec",
        message: format!("`gesture` declaration refused: {e}"),
        span: a.span,
    })
}

/// The first refusal among the literals that a gesture is or chooses from. A choice can be an
/// empty text, which is no gesture.
fn gesture_error(value: &Expr, choice: bool) -> Option<exact_motion::gesture::GestureError> {
    match value {
        Expr::Str(text, _) if choice && text.is_empty() => None,
        Expr::Str(text, _) => exact_motion::gesture::parse_gesture_dsl(text).err(),
        Expr::Ternary(_, yes, no, _)
        | Expr::Match {
            some: yes,
            none: no,
            ..
        } => gesture_error(yes, true).or_else(|| gesture_error(no, true)),
        Expr::EnumMatch { arms, .. } => arms.iter().find_map(|arm| gesture_error(&arm.body, true)),
        _ => None,
    }
}

/// CSS sizing of an embedded document (LLP 1241).
pub const FRAME_SIZING: &str = "frame-sizing";
/// A web header action whose title is supplied by the app.
pub const BAR_ACTION_KEY: &str = "exact-bar-action";
/// Its value, in place of "close", on a button that shows the Close symbol.
pub const BAR_ACTION_SYMBOL: &str = "symbol";
/// Reserved dataset key for frames that request the document's height.
pub const FRAME_SIZING_KEY: &str = "exact-frame-sizing";
/// The boundary for cutting a replacement to its UTF-16 budget.
pub const MAXLENGTH_BOUNDARY: &str = "-exact-maxlength-boundary";
/// Opt into native Find in a text area.
pub const EDITOR_FIND: &str = "-exact-find";
/// Opt into the web Markdown editor's block menu.
pub const BLOCK_HANDLES: &str = "-exact-block-handles";
/// Reserved dataset key for the editor upgrade.
pub const BLOCK_HANDLES_KEY: &str = "exact-block-handles";
/// The part of an element's box where its layout pan can start. On an element inside that box,
/// `none` keeps the pan from starting there.
pub const PAN_START: &str = "-exact-pan-start";
/// Reserved dataset key for the start of a layout pan.
pub const PAN_START_KEY: &str = "exact-pan-start";
/// Reserved dataset key of a `pan` with a condition. It is `none` while the pan is off and
/// absent while it is on.
pub const PAN_KEY: &str = "exact-pan";

/// The value of [`PAN_KEY`] for `pan=(drawing ? none : move)`.
fn pan_switch(a: &Attr) -> Option<Attr> {
    let switch = contract_syntax::switched_handler(&a.name, &a.value).1?;
    let (off, on) = (Expr::Str("none".into(), a.span), Expr::None(a.span));
    let (yes, no) = if switch.off { (off, on) } else { (on, off) };
    Some(Attr {
        value: Expr::Ternary(
            contract_syntax::Part::new(switch.condition.clone()),
            yes.into(),
            no.into(),
            a.span,
        ),
        ..a.clone()
    })
}

/// Reserved dataset keys carry literal browser declarations without adding layout nodes.
pub const PAINT_PARTS: &[(&str, &str, &str)] = &[
    (FRAME_SIZING, FRAME_SIZING_KEY, FRAME_SIZING),
    (EDITOR_FIND, "exact-find", EDITOR_FIND),
    (BLOCK_HANDLES, BLOCK_HANDLES_KEY, BLOCK_HANDLES),
    (
        MAXLENGTH_BOUNDARY,
        "exact-maxlength-boundary",
        MAXLENGTH_BOUNDARY,
    ),
    (PAN_START, PAN_START_KEY, PAN_START),
    (
        "::slider-track height",
        "exact-slider-track-height",
        "height",
    ),
    (
        "::slider-track background-color",
        "exact-slider-track-color",
        "background-color",
    ),
    (
        "::slider-fill background-color",
        "exact-slider-fill",
        "background-color",
    ),
    (
        "::slider-thumb box-shadow",
        "exact-slider-thumb-shadow",
        "box-shadow",
    ),
    (
        ":hover::slider-thumb box-shadow",
        "exact-slider-thumb-hover-shadow",
        "box-shadow",
    ),
    (
        ":active::slider-thumb box-shadow",
        "exact-slider-thumb-active-shadow",
        "box-shadow",
    ),
    (
        "::slider-thumb transition",
        "exact-slider-thumb-transition",
        "transition",
    ),
    (HINT_SIZE, HINT_SIZE_KEY, "font-size"),
    ("::slider-thumb width", "exact-slider-thumb-size", "width"),
    (
        "::slider-thumb background-color",
        "exact-slider-thumb-color",
        "background-color",
    ),
    (
        "::color-swatch border-width",
        "exact-swatch-border",
        "border-width",
    ),
    (
        "::color-swatch border-radius",
        "exact-swatch-radius",
        "border-radius",
    ),
    (
        "::backdrop backdrop-filter",
        "exact-backdrop-filter",
        "backdrop-filter",
    ),
    (
        crate::route_parts::NEW,
        "exact-view-transition-new",
        "animation",
    ),
    (
        crate::route_parts::OLD,
        "exact-view-transition-old",
        "animation",
    ),
];

pub(crate) fn part_key(name: &str) -> Option<&'static str> {
    crate::part_colors::key(name).or_else(|| {
        PAINT_PARTS
            .iter()
            .find(|row| row.0 == name)
            .map(|row| row.1)
    })
}

/// Marks a placeholder binding that carries alternatives separated by line feeds.
pub const HINT_CHOICES_KEY: &str = "exact-placeholder-choices";
/// Dataset key for the size of a text field's hint.
pub const HINT_SIZE_KEY: &str = "exact-placeholder-size";
pub(crate) const HINT_SIZE: &str = "::placeholder font-size";

/// Use the field font's parser and relative units without changing its metrics.
pub fn hint_size(value: &str) -> Option<String> {
    hint_css(match value.parse() {
        Ok(n) => StyleValue::Number(n),
        Err(_) => StyleValue::Text(value.into()),
    })
}

fn hint_css(input: StyleValue<'_>) -> Option<String> {
    use exact_kernel_style::{style::css, StyleId, StyleProps};
    if let StyleValue::Text(value) = &input {
        if value.contains(['"', '\\', '<', '>']) || value.chars().any(char::is_control) {
            return None;
        }
    }
    let mut style = StyleProps::default();
    let id = StyleId::FontSize;
    // The publisher reads this literal without the app's theme.
    if exact_kernel_style::style::theme::measured(id, &input).is_some() {
        return None;
    }
    style.set_dynamic(id, &input).ok()?;
    crate::cx::check_range(id, &style).ok()?;
    if !style.mask.has(id) || !style.font_size.is_finite() || style.font_size < 0.0 {
        return None;
    }
    let mut size = String::new();
    if let Some((unit, n)) = style.relative.get(id) {
        css::relative_into(&mut size, unit, n, None).then_some(size)
    } else {
        css::number_into(&mut size, style.font_size);
        size.push_str("px");
        Some(size)
    }
}

/// Check the literal before using it in both a CSS attribute selector and a declaration.
pub fn part_value(property: &str, value: &str) -> bool {
    match property {
        "font-size" => hint_size(value).is_some(),
        BLOCK_HANDLES | EDITOR_FIND => value == "true",
        MAXLENGTH_BOUNDARY => value == "grapheme",
        PAN_START => pan_start_inside(value) || pan_start_band(value),
        FRAME_SIZING => matches!(value, "auto" | "content-height"),
        "transition" => {
            use exact_motion::{Property, TimingFunction, TransitionProperty, Transitions};
            !value.contains(['"', '\\', '<', '>'])
                && !value.chars().any(char::is_control)
                && Transitions::parse(value).is_ok_and(|ts| {
                    matches!(ts.0.as_slice(), [t]
                        if t.property == TransitionProperty::Property(Property::BoxShadow)
                        && matches!(t.timing, TimingFunction::Easing(_)))
                })
        }
        "box-shadow" => {
            !value.contains(['"', '\\', '<', '>'])
                && !value.chars().any(char::is_control)
                && exact_kernel_style::style::BoxShadows::check(value).is_ok()
        }
        "background-color" => value.strip_prefix('#').is_some_and(|hex| {
            matches!(hex.len(), 6 | 8) && hex.bytes().all(|b| b.is_ascii_hexdigit())
        }),
        "border-width" | "border-radius" | "height" | "width" => {
            let pixels = value.strip_suffix("px").unwrap_or(value);
            pixels.bytes().all(|b| b.is_ascii_digit()) && pixels.parse::<u16>().is_ok()
        }
        "animation" => exact_motion::Animations::parse(value).is_ok(),
        "backdrop-filter" => value
            .strip_prefix("blur(")
            .and_then(|s| s.strip_suffix("px)"))
            .is_some_and(|s| {
                s.bytes().all(|b| b.is_ascii_digit() || b == b'.')
                    && !s.ends_with('.')
                    && s.parse::<f32>().is_ok_and(|n| (0.0..=64.0).contains(&n))
            }),
        _ => false,
    }
}

/// Whether a `pan` around the element can start in it.
fn pan_start_inside(value: &str) -> bool {
    matches!(value, "auto" | "none")
}

/// Whether every choice of `value` is one that an element without a `pan` can have.
pub(crate) fn bounds_outer_pan(value: &Expr) -> bool {
    literals(value, pan_start_inside)
}

/// A side of the box, a space and a positive length in pixels.
fn pan_start_band(value: &str) -> bool {
    value.split_once(' ').is_some_and(|(side, length)| {
        matches!(
            side,
            "left" | "right" | "top" | "bottom" | "inline-start" | "inline-end"
        ) && length.strip_suffix("px").is_some_and(|n| {
            n.starts_with(|c: char| c.is_ascii_digit())
                && n.ends_with(|c: char| c.is_ascii_digit())
                && n.bytes().all(|b| b.is_ascii_digit() || b == b'.')
                && n.parse::<f32>().is_ok_and(|n| n > 0.0 && n.is_finite())
        })
    })
}

/// Whether a value is a literal, or a choice between literals, that `accepts` admits.
fn literals(value: &Expr, accepts: fn(&str) -> bool) -> bool {
    match value {
        Expr::Str(text, _) => accepts(text),
        Expr::Ternary(_, yes, no, _) => literals(yes, accepts) && literals(no, accepts),
        _ => false,
    }
}

pub(crate) fn paint_part(name: &str) -> bool {
    name == HINT_SIZE
        || name.starts_with("::selection ")
        || matches!(
            name,
            "scrollbar-color"
                | FRAME_SIZING
                | BLOCK_HANDLES
                | EDITOR_FIND
                | MAXLENGTH_BOUNDARY
                | PAN_START
        )
        || name.starts_with("::backdrop ")
        || name.starts_with("::color-swatch ")
        || name.starts_with("::slider-")
        || name.starts_with(":hover::slider-thumb ")
        || name.starts_with(":active::slider-thumb ")
        || crate::route_parts::declares(name)
}

fn hint_choices(a: &Attr) -> bool {
    a.name == "placeholder" && matches!(a.value, Expr::List(..))
}

impl Lowerer<'_> {
    fn fits_placeholder(&self) -> bool {
        self.profile != crate::Profile::Terminal
            && matches!(
                self.cx.named_host,
                None | Some("ios" | "macos" | "web" | "android" | "linux" | "windows")
            )
    }

    pub(crate) fn placeholder_choices(
        &self,
        tag: &str,
        attrs: &[Attr],
        a: &Attr,
        scope: &Scope,
    ) -> Result<Option<Attr>, LowerError> {
        if !matches!(tag, "input" | "textarea") || !hint_choices(a) {
            return Ok(None);
        }
        if tag != "input"
            || !crate::controls::sized_input(tag, attrs)
            || contract_syntax::input_control(tag, attrs).is_some()
            || self.in_header
            || self.bottom_toolbar_parent
            || self.menu_parent == Some(crate::menu_rows::Parent::Alert)
            || attrs.iter().any(|a| {
                a.name == "-exact-text-axis"
                    || a.name == "field-sizing"
                        && !matches!(&a.value, Expr::Str(v, _) if v == "fixed")
            })
        {
            return err("lower-attr-tag", "Use a list of `placeholder` alternatives on a fixed single-line input in the page, or use one placeholder string.", a.span);
        }
        let Expr::List(items, span) = &a.value else {
            unreachable!()
        };
        use contract_syntax::TemplatePart::{Expr as Part, Text};

        if items.is_empty()
            || items
                .iter()
                .any(|item| matches!(item, Expr::Str(s, _) if s.is_empty()))
        {
            return err(
                "lower-attr-value",
                "Give `placeholder` at least one string. Each string must contain text.",
                a.span,
            );
        }
        for item in items.iter() {
            if matches!(item, Expr::Str(..)) {
                continue;
            }
            if !contract_types::infer(item, scope, &self.types.shapes)
                .is_ok_and(|ty| ty.is_string())
            {
                return err(
                    "lower-attr-value",
                    "Use a string for each `placeholder` alternative.",
                    item.span(),
                );
            }
        }
        // Select before replacing line breaks, which never makes a hint empty.
        let fallback;
        let items = if self.fits_placeholder() {
            &items[..]
        } else {
            fallback = items
                .iter()
                .cloned()
                .reduce(|earlier, later| crate::labelled_by::fallback(later, earlier))
                .unwrap();
            std::slice::from_ref(&fallback)
        };
        // Only the separators inserted here may reach the field as line feeds.
        let mut parts = Vec::new();
        for (i, item) in items.iter().enumerate() {
            if i > 0 {
                parts.push(Text("\n".into()));
            }
            if let Expr::Str(text, _) = item {
                parts.push(Text(text.replace("\r\n", " ").replace(['\r', '\n'], " ")));
                continue;
            }
            let mut text = item.clone();
            for end in ["\r\n", "\r", "\n"] {
                let at = item.span();
                text = Expr::Call(
                    contract_types::BUILTIN_REPLACE_ALL.into(),
                    vec![text, Expr::Str(end.into(), at), Expr::Str(" ".into(), at)].into(),
                    at,
                );
            }
            parts.push(Part(text));
        }
        Ok(Some(Attr {
            value: Expr::Template(parts, *span),
            ..a.clone()
        }))
    }

    // Resolve fixed lengths before the dataset loses the distinction between
    // numbers and text. The browser can then use the same rules for every arm.
    fn resolve_hint_size(&self, value: &mut Expr, from_class: bool) -> Option<()> {
        match value {
            // An absent class leaves the hint at the editor's size.
            Expr::None(_) if from_class => {}
            Expr::Ternary(_, yes, no, _) => {
                self.resolve_hint_size(yes, from_class)?;
                self.resolve_hint_size(no, from_class)?;
            }
            Expr::Str(text, _) => {
                if let Some((kind, values)) = crate::theme::measure_values(&self.cx, text) {
                    let (exact_forma::Kind::Length, [length]) = (kind, values.as_slice()) else {
                        return None;
                    };
                    text.clone_from(length);
                }
                hint_css(StyleValue::Text(text.as_str().into()))?;
            }
            Expr::Number(n, _) => {
                hint_css(StyleValue::Number(*n))?;
            }
            _ => return None,
        }
        Some(())
    }

    pub(crate) fn check_hint_size(&mut self, attr: &Attr, from_class: bool) -> Option<Attr> {
        let native = self.cx.android_target
            || matches!(
                self.cx.refusing_host(),
                Some("ios" | "macos" | "linux" | "windows")
            );
        let (id, message) = if !(native || self.cx.web_target)
            || self.profile == crate::Profile::Terminal
        {
            ("lower-attr-tag", "`::placeholder font-size` requires the web, iOS, macOS, Linux, Windows or Android. Remove it to use the field's font size.")
        } else {
            let mut resolved = attr.clone();
            if self
                .resolve_hint_size(&mut resolved.value, from_class)
                .is_some()
            {
                if !native {
                    return Some(resolved);
                }
                let pixels = match &resolved.value {
                    Expr::Number(n, _) => Some(*n),
                    Expr::Str(s, _) => s.strip_suffix("px").and_then(|v| v.parse().ok()),
                    _ => None,
                };
                if let Some(size) = pixels.filter(|n| (1.0..=127.0).contains(n) && n.fract() == 0.0)
                {
                    resolved.value = Expr::Str(size.to_string(), attr.span);
                    return Some(resolved);
                }
            }
            let remedy = if native {
                "On iOS, macOS, Linux, Windows and Android, set `::placeholder font-size` to a fixed whole number from 1 to 127, such as 16."
            } else {
                r#"Set `::placeholder font-size` to a size such as 16 or "0.9rem", a length token with one value across modes and platforms, or a choice such as (compact ? 14 : 16)."#
            };
            ("lower-attr-value", remedy)
        };
        let error = LowerError {
            id,
            message: message.into(),
            span: attr.span,
        };
        // A shared style can bring the same invalid declaration to many fields.
        if !self.errors.contains(&error) {
            self.errors.push(error);
        }
        None
    }

    fn check_custom(&self, attr: &Attr, scope: &Scope) -> Result<(), LowerError> {
        if let Some(error) = refused(attr) {
            return Err(error);
        }
        let name = &attr.name;
        let ty = contract_types::infer(&attr.value, scope, &self.types.shapes).map_err(|e| {
            LowerError {
                id: e.id,
                message: e.message,
                span: e.span,
            }
        })?;
        let scalar = match &ty {
            Ty::Option(inner) => inner.as_ref(),
            t => t,
        };
        if !matches!(scalar, Ty::String | Ty::Enum(_) | Ty::Number | Ty::Unknown) {
            return err("lower-attr-value", custom_type_error(name), attr.span);
        }
        Ok(())
    }

    /// An element's `data-` words (and declarative `gesture` attribute, `LLP 1215.002` D1),
    /// lowered beside its other bindings (a refusal joins the run's errors); `head` takes none.
    pub(crate) fn data_row(
        &mut self,
        tag: &str,
        attrs: &[Attr],
        class_len: usize,
        scope: &Scope,
        locals: u16,
        bindings: &mut Vec<BindingsRow>,
        origins: &mut Option<Vec<crate::Origin>>,
    ) {
        if let Some(e) = attrs
            .iter()
            .find(|a| a.name == "hatch")
            .and_then(|a| hatch_refusal(tag, a))
        {
            self.errors.push(e);
        }
        let gesture_attr = attrs.iter().find(|a| a.name == "gesture");
        let mut gesture_ok = false;
        if let Some(g) = gesture_attr {
            if let Some(e) = gesture_refusal(tag, g) {
                self.errors.push(e);
            } else {
                gesture_ok = true;
            }
        }
        let literal = gesture_attr.is_some_and(|g| matches!(g.value, Expr::Str(..)));
        // A layout pan has no clause, so its release carries only the velocity.
        let layout_pan = attrs.iter().any(|a| a.name == "pan");
        for (event, scalars, unmet, message) in [
            (
                "dblclick",
                0,
                !literal,
                r#"`dblclick` with a `TapEvent` needs a literal tap declaration. Use `gesture="tap(taps=2)"` on this element."#,
            ),
            (
                "panrelease",
                2,
                !literal || layout_pan,
                r#"`panrelease` with a `PanEvent` needs a literal pan declaration and no `pan` handler. Use `gesture="pan(y)"` on this element."#,
            ),
        ] {
            let takes_record = |a: &&Attr| {
                a.name == event
                    && self
                        .handler_target(a)
                        .is_ok_and(|(_, args, _, params)| params.len() > args.len() + scalars)
            };
            if let Some(a) = attrs.iter().find(takes_record).filter(|_| unmet) {
                self.errors.push(LowerError {
                    id: "lower-gesture-handler",
                    message: message.into(),
                    span: a.span,
                });
            }
        }
        let mut words: Vec<&Attr> = attrs.iter().filter(|a| word(&a.name).is_some()).collect();
        let pan = attrs.iter().find(|a| a.name == "pan").and_then(pan_switch);
        if let Some(a) = &pan {
            if let Some(sites) = &mut self.sites {
                sites.pan_switch.get_or_insert(a.span);
            }
            words.push(a);
        }
        for a in attrs.iter().filter(|a| custom(tag, &a.name)) {
            match self.check_custom(a, scope) {
                Err(error) => self.errors.push(error),
                Ok(()) if self.cx.web_target || tag == "head" => words.push(a),
                Ok(()) => {}
            }
        }
        if let (Some(sites), "dialog") = (&mut self.sites, tag) {
            sites.backdrops.extend(crate::sites::Backdrop::of(attrs));
        }
        let mut hint_size = None;
        for (index, a) in attrs
            .iter()
            .enumerate()
            .filter(|(_, a)| paint_part(&a.name))
        {
            if a.name == MAXLENGTH_BOUNDARY {
                let attr = |name: &str| attrs.iter().find(|a| a.name == name).map(|a| &a.value);
                let field = tag == "textarea"
                    || tag == "input"
                        && match attr("type") {
                            None => true,
                            Some(Expr::Str(ty, _)) => {
                                let ty = ty.to_ascii_lowercase();
                                exact_kernel_style::control::maxlength_for_type(&ty, 0).is_some()
                                    && (ty != "email"
                                        || matches!(
                                            attr("multiple"),
                                            None | Some(Expr::Bool(false, _))
                                        ))
                            }
                            _ => false,
                        };
                if self.profile == crate::Profile::Terminal
                    || !matches!(self.cx.shortcut_platform, None | Some("ios" | "macos"))
                {
                    self.errors.push(LowerError {
                        id: "lower-attr-tag",
                        message: "Remove `-exact-maxlength-boundary` to keep the usual UTF-16 limit, or target iOS or macOS.".into(),
                        span: a.span,
                    });
                } else if !field
                    || attr("maxlength").is_none()
                    || !matches!(&a.value, Expr::Str(s, _) if part_value(MAXLENGTH_BOUNDARY, s))
                {
                    self.errors.push(LowerError {
                        id: "lower-attr-value",
                        message: r#"Write `-exact-maxlength-boundary="grapheme"` on a `textarea` or a single-value text `input` with a fixed type and `maxlength`."#.into(),
                        span: a.span,
                    });
                } else {
                    words.push(a);
                }
                continue;
            }
            if a.name == EDITOR_FIND {
                if self.profile == crate::Profile::Terminal
                    || !matches!(self.cx.shortcut_platform, None | Some("ios" | "macos"))
                {
                    self.errors.push(LowerError {
                        id: "lower-attr-tag",
                        message:
                            "Remove `-exact-find` or target iOS or macOS for Find in a text area."
                                .into(),
                        span: a.span,
                    });
                } else if tag != "textarea" || !matches!(a.value, Expr::Bool(..)) {
                    self.errors.push(LowerError {
                        id: "lower-attr-value",
                        message: "Use `-exact-find=true` or `false` on a `textarea`.".into(),
                        span: a.span,
                    });
                } else if matches!(a.value, Expr::Bool(true, _)) {
                    words.push(a);
                }
                continue;
            }
            if a.name == BLOCK_HANDLES {
                let markdown = tag == "textarea"
                    && attrs.iter().any(|a| {
                        a.name == "markup" && matches!(&a.value, Expr::Str(s, _) if s == "markdown")
                    });
                if !markdown || !matches!(a.value, Expr::Bool(..)) {
                    self.errors.push(LowerError {
                        id: "lower-attr-value",
                        message: r#"Use `-exact-block-handles=true` or `false` on a `textarea` with `markup="markdown"`."#.into(),
                        span: a.span,
                    });
                } else if matches!(a.value, Expr::Bool(true, _)) {
                    if let Some(sites) = &mut self.sites {
                        sites.block_handles.get_or_insert(a.span);
                    }
                    words.push(a);
                }
                continue;
            }
            // `check_route_parts` has read these.
            if crate::route_parts::declares(&a.name) {
                words.push(a);
                continue;
            }
            if a.name == PAN_START {
                if !literals(&a.value, |start| part_value(PAN_START, start)) {
                    self.errors.push(LowerError {
                        id: "lower-attr-value",
                        message: r#"Set `-exact-pan-start` to `auto` or to a side and a positive length in px, as in "inline-start 20px". The sides are left, right, top, bottom, inline-start and inline-end. On an element inside the one with `pan`, `none` keeps the pan from starting there. Write a literal or a choice between literals."#.into(),
                        span: a.span,
                    });
                } else if attrs.iter().any(|a| a.name == "pan")
                    && !literals(&a.value, |start| start != "none")
                {
                    self.errors.push(LowerError {
                        id: "lower-attr-value",
                        message: "`-exact-pan-start=\"none\"` goes on an element inside the one with `pan`. To turn off the pan of this element, write `pan=(off ? none : action)`.".into(),
                        span: a.span,
                    });
                } else if !literals(&a.value, |start| start == "auto") {
                    if let Some(sites) = &mut self.sites {
                        sites.pan_start.get_or_insert(a.span);
                    }
                    words.push(a);
                }
                continue;
            }
            if a.name == FRAME_SIZING {
                match (tag, &a.value) {
                    ("iframe", Expr::Str(value, _)) if part_value(FRAME_SIZING, value) => {
                        if let Some(sites) = &mut self.sites {
                            sites.frame_sizing.insert(a.span);
                        }
                        if value != "auto" {
                            words.push(a);
                        }
                    }
                    ("iframe", _) => self.errors.push(LowerError {
                        id: "lower-attr-value",
                        message: "Set `frame-sizing` to the literal `auto` or `content-height`."
                            .into(),
                        span: a.span,
                    }),
                    _ => self.errors.push(LowerError {
                        id: "lower-attr-tag",
                        message: "Use `frame-sizing` only on an `iframe`.".into(),
                        span: a.span,
                    }),
                }
                continue;
            }
            if a.name.starts_with("::backdrop ") {
                if tag != "dialog" {
                    self.errors.push(LowerError {
                        id: "lower-attr-tag",
                        message: "Use `::backdrop` only on a dialog.".into(),
                        span: a.span,
                    });
                    continue;
                }
            }
            if crate::part_colors::key(&a.name).is_some() {
                match self.check_part_colors(a, scope) {
                    Ok(()) => words.push(a),
                    Err(error) => self.errors.push(error),
                }
                continue;
            }
            if a.name == HINT_SIZE {
                let apple = matches!(self.cx.refusing_host(), Some("ios" | "macos"));
                if apple
                    && (self.in_header || self.bottom_toolbar_parent)
                    && crate::search::is_search(tag, attrs)
                {
                    self.errors.push(LowerError {
                        id: "lower-attr-tag",
                        message: "A system search bar sets its own hint size. Remove `::placeholder font-size` or put the search field in the page.".into(),
                        span: a.span,
                    });
                    continue;
                }
                if apple
                    && attrs.iter().any(|a| {
                        a.name == "-exact-text-axis"
                            || a.name == "field-sizing"
                                && !matches!(&a.value, Expr::Str(v, _) if v == "fixed")
                    })
                {
                    self.errors.push(LowerError {
                        id: "lower-attr-tag",
                        message: "On iOS and macOS, a field sized from its content measures the hint in the editor’s font. Remove `::placeholder font-size` or use a fixed field.".into(),
                        span: a.span,
                    });
                    continue;
                }
                if let Some(message) = crate::fields::placeholder_refusal(&a.name, tag, attrs) {
                    self.errors.push(LowerError {
                        id: "lower-attr-tag",
                        message,
                        span: a.span,
                    });
                } else {
                    hint_size = self.check_hint_size(a, index < class_len);
                }
                continue;
            }
            let swatch = a.name.starts_with("::color-swatch ");
            let slider = a.name.contains("::slider-");
            let owner = if swatch || slider {
                let input_type = if slider { "range" } else { "color" };
                tag == "input"
                    && attrs.iter().any(|a| {
                        a.name == "type" && matches!(&a.value, Expr::Str(s, _) if s == input_type)
                    })
            } else {
                true
            };
            let literal = match &a.value {
                Expr::Str(text, _) => Some(text.clone()),
                Expr::Number(n, _) if swatch || slider => Some(n.to_string()),
                _ => None,
            };
            if owner
                && PAINT_PARTS.iter().any(|&(name, _, property)| {
                    name == a.name && literal.as_deref().is_some_and(|v| part_value(property, v))
                })
            {
                words.push(a);
            } else {
                self.errors.push(LowerError {
                    id: "lower-attr-tag",
                    message: if a.name.starts_with("::selection ") {
                        "Use color or background-color in ::selection.".into()
                    } else if slider {
                        "Use a range input with a literal track height, thumb width, thumb box-shadow, thumb transition on box-shadow or part background-color.".into()
                    } else if swatch {
                        "Use literal border-width or border-radius in whole pixels on an input type=\"color\" ::color-swatch.".into()
                    } else {
                        "Use `background-color` or a single `backdrop-filter` blur from 0px to 64px in `::backdrop`.".into()
                    },
                    span: a.span,
                });
            }
        }
        if gesture_ok {
            if let Some(g) = gesture_attr {
                words.push(g);
            }
        }
        words.extend(hint_size.as_ref());
        let choices = attrs
            .iter()
            .find(|a| tag == "input" && hint_choices(a) && self.fits_placeholder())
            .map(|a| Attr {
                name: HINT_CHOICES_KEY.into(),
                value: Expr::Str("true".into(), a.span),
                span: a.span,
                written: false,
            });
        words.extend(choices.as_ref());
        if words.is_empty() {
            return;
        }
        let lowered = if tag == "head" {
            err(
                "lower-attr-tag",
                format!(
                    "`head` takes only {}; `{}` is not one",
                    crate::tags::HEAD_FIELDS.join(", "),
                    words[0].name
                ),
                words[0].span,
            )
        } else {
            self.dataset_bindings(&words, scope, locals, bindings)
        };
        if let Err(e) = lowered {
            self.errors.push(e);
        }
        if let Some(origins) = origins {
            origins.resize(bindings.len(), crate::Origin::Own(None));
        }
    }

    /// A node's `data-` words as its one `dataset` row: keys sorted, the
    /// last binding of a word winning, each value a string, number or bool
    /// (or an option of one, absent when none), evaluated with the node's
    /// bindings — the module props' rule (LLP 1024 D1).
    pub(crate) fn dataset_bindings(
        &mut self,
        attrs: &[&Attr],
        scope: &Scope,
        locals: u16,
        bindings: &mut Vec<BindingsRow>,
    ) -> Result<(), LowerError> {
        let mut keyed: std::collections::BTreeMap<&str, &Attr> = Default::default();
        for a in attrs {
            if a.name == "gesture" {
                keyed.insert("exact-gesture", a);
                continue;
            }
            if a.name == "pan" {
                keyed.insert(PAN_KEY, a);
                continue;
            }
            if let Some(key) = part_key(&a.name) {
                keyed.insert(key, a);
                continue;
            }
            if !a.written && word(&a.name) == Some(BAR_ACTION_KEY) {
                keyed.insert(BAR_ACTION_KEY, a);
                continue;
            }
            if let Some(e) = refused(a) {
                return Err(e);
            }
            keyed.insert(word(&a.name).unwrap_or(&a.name), a);
        }
        let mut asm = Asm::new();
        let mut depth = locals;
        for (key, a) in &keyed {
            asm.str(self.b.str(key));
            let ty = crate::expr::compile(self, &mut asm, &a.value, scope, &mut depth)?;
            let scalar = |t: &Ty| {
                matches!(
                    t,
                    Ty::String | Ty::Enum(_) | Ty::Number | Ty::Bool | Ty::Unknown
                )
            };
            let admitted = match &ty {
                Ty::Option(inner) => scalar(inner),
                t => scalar(t),
            };
            if !admitted {
                return err(
                    "lower-data-value",
                    format!(
                        "`{}` is a string, number or bool, or an option of one",
                        a.name
                    ),
                    a.span,
                );
            }
        }
        let at = keyed.values().last().map_or_else(Span::default, |a| a.span);
        asm.native_props(crate::expr::members(keyed.len(), at)?);
        let written = attrs.iter().any(|a| a.written);
        bindings.push(crate::prop_row(PropId::Dataset, self.b.code(asm), written));
        Ok(())
    }
}

#[cfg(test)]
#[path = "dataset_tests.rs"]
mod tests;
