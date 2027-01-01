//! The one look of each control that Exact draws itself (LLP 1172.023.007 D7, LLP 1172.020 E12).
//! The rows go before the author's, so a class or an element's own row wins, and what is written
//! about a box holds for the control.

use crate::attrs::{result_arms, sizing};
use crate::{LowerError, Lowerer};
use contract_syntax::{Attr, BinOp, Expr, Node, Span};

type Rows = &'static [(&'static str, &'static str)];

/// Rows by a word, the last for any other.
type Sheet = &'static [(&'static str, Rows)];

/// The app's choice of the renderer that draws the same on every platform.
pub(crate) fn chosen(manifest: Option<&serde_json::Value>) -> bool {
    manifest.is_some_and(|m| m["renderer"] == "uniform")
}

const BUTTON: Rows = &[
    ("display", "flex"),
    ("align-items", "center"),
    ("justify-content", "center"),
    ("box-sizing", "border-box"),
    ("gap", "6px"),
    ("font-weight", "500"),
];

/// By `-exact-control-size`.
const SIZES: Sheet = &[
    (
        "mini",
        &[
            ("font-size", "12px"),
            ("padding", "2px 8px"),
            ("border-radius", "6px"),
        ],
    ),
    (
        "small",
        &[
            ("font-size", "13px"),
            ("padding", "4px 10px"),
            ("border-radius", "8px"),
        ],
    ),
    (
        "large",
        &[
            ("font-size", "17px"),
            ("padding", "14px 20px"),
            ("border-radius", "14px"),
        ],
    ),
    (
        "extra-large",
        &[
            ("font-size", "19px"),
            ("padding", "18px 24px"),
            ("border-radius", "16px"),
        ],
    ),
    (
        "medium",
        &[
            ("font-size", "15px"),
            ("padding", "8px 14px"),
            ("border-radius", "10px"),
        ],
    ),
];

/// The same for a segment, which has a border and stands two points inside its track.
const SEGMENT_SIZES: Sheet = &[
    (
        "mini",
        &[
            ("font-size", "12px"),
            ("padding", "0px 8px"),
            ("border-radius", "4px"),
        ],
    ),
    (
        "small",
        &[
            ("font-size", "13px"),
            ("padding", "1px 10px"),
            ("border-radius", "6px"),
        ],
    ),
    (
        "large",
        &[
            ("font-size", "17px"),
            ("padding", "11px 20px"),
            ("border-radius", "12px"),
        ],
    ),
    (
        "extra-large",
        &[
            ("font-size", "19px"),
            ("padding", "15px 24px"),
            ("border-radius", "14px"),
        ],
    ),
    (
        "medium",
        &[
            ("font-size", "15px"),
            ("padding", "5px 14px"),
            ("border-radius", "8px"),
        ],
    ),
];

/// By `-exact-corner-style`, over the corners of the size.
const CORNERS: Sheet = &[
    ("small", &[("border-radius", "6px")]),
    ("medium", &[("border-radius", "10px")]),
    ("large", &[("border-radius", "16px")]),
    ("capsule", &[("border-radius", "999px")]),
    ("circle", &[("border-radius", "999px")]),
    ("dynamic", &[]),
];

/// Where a caption narrower than its button stands, by `text-align`.
const SIDES: Sheet = &[
    ("start", &[("justify-content", "start")]),
    ("left", &[("justify-content", "start")]),
    ("justify", &[("justify-content", "start")]),
    ("end", &[("justify-content", "end")]),
    ("right", &[("justify-content", "end")]),
    ("center", &[("justify-content", "center")]),
];

/// `buttonStyle` by the look its row in the schema names.
const LOOKS: Sheet = &[
    (
        "text",
        &[
            ("color", INK),
            (":disabled color", FAINT),
            (":active background-color", WASH),
            (":hover background-color", WASH),
        ],
    ),
    (
        "fill",
        &[
            ("color", PAPER),
            ("background-color", INK),
            (":disabled color", FAINT),
            (":disabled background-color", WASH),
            (":active background-color", "light-dark(#4a4a52, #c6c6cc)"),
            (":hover background-color", "light-dark(#33333a, #dcdce0)"),
        ],
    ),
    (
        "soft",
        &[
            ("color", INK),
            ("background-color", "light-dark(#1b1b1f24, #f4f4f633)"),
            (":disabled color", FAINT),
            (
                ":active background-color",
                "light-dark(#1b1b1f42, #f4f4f657)",
            ),
            (
                ":hover background-color",
                "light-dark(#1b1b1f30, #f4f4f640)",
            ),
        ],
    ),
    (
        "glass",
        &[
            ("color", INK),
            ("backgroundMaterial", "glass"),
            (":disabled color", FAINT),
            ("-exact-press-opacity", "0.7"),
        ],
    ),
    (
        "glass-fill",
        &[
            ("color", PAPER),
            // Behind the glass. AppKit leaves the tint out in a window that is not in front.
            ("background-color", INK),
            ("backgroundMaterial", "glass"),
            ("-exact-glass-tint", INK),
            (":disabled opacity", "0.4"),
            ("-exact-press-opacity", "0.7"),
        ],
    ),
    (
        "ua",
        &[
            ("color", INK),
            ("background-color", WASH),
            (":disabled color", FAINT),
            (
                ":active background-color",
                "light-dark(#1b1b1f2e, #f4f4f640)",
            ),
            (
                ":hover background-color",
                "light-dark(#1b1b1f1c, #f4f4f62b)",
            ),
        ],
    ),
];

/// What a press and a pointer change where a state or the app chooses the colours. Both the light
/// and the dark text can be read on this grey. A host shows `:hover` by itself and takes no choice
/// there.
const TOUCHED: Rows = &[
    (":active background-color", "#8a8a92"),
    (":hover opacity", "0.85"),
];

/// A button that is pressed, checked or chosen. It stays so while it is disabled.
const ON: Rows = &[
    (":checked color", PAPER),
    (":checked background-color", INK),
    (":disabled opacity", "0.4"),
];

/// The same for a button of glass, whose `background-color` is behind the glass.
const GLASS_ON: Rows = &[(":checked -exact-glass-tint", INK)];

/// The glass of a `buttonStyle` that asks for a clear one.
const CLEAR: Sheet = &[
    ("clear", &[("backgroundMaterial", "glass-clear")]),
    ("", &[]),
];

/// A button that deletes or discards, by its look.
const DESTRUCTIVE: Sheet = &[
    ("fill", &[(":destructive background-color", RED)]),
    (
        "glass-fill",
        &[
            (":destructive background-color", RED),
            (":destructive -exact-glass-tint", RED),
        ],
    ),
    ("ua", &[(":destructive color", RED)]),
];

/// A segment, and the one that is chosen, raised in the track.
const SEGMENT: Rows = &[
    ("color", INK),
    ("flex-grow", "1"),
    ("border", "1px solid transparent"),
    (":checked background-color", "light-dark(#ffffff, #6a6a74)"),
    (":checked border-color", "light-dark(#1b1b1f2e, #1b1b1f00)"),
    (":disabled opacity", "0.4"),
    (
        ":active background-color",
        "light-dark(#ffffff99, #6a6a7499)",
    ),
    (":hover opacity", "0.85"),
];

/// What a row of segments is around them.
const TRACK: Rows = &[("background-color", WASH), ("padding", "2px")];

/// Marks what a track hands to its segments. No attribute has this name.
const IN_TRACK: &str = "ua:segment";

pub(crate) fn in_track(span: Span) -> Attr {
    row(IN_TRACK, Expr::Bool(true, span))
}

/// How high a line is with the letters of any size in [`SIZES`].
const LINE: f64 = 20.;

/// The second line of a button.
const SUBTITLE: Rows = &[("font-size", "0.8em"), ("font-weight", "400")];

const INK: &str = "light-dark(#1b1b1f, #f4f4f6)";
const PAPER: &str = "light-dark(#ffffff, #1b1b1f)";
const FAINT: &str = "light-dark(#1b1b1f66, #f4f4f666)";
const WASH: &str = "light-dark(#1b1b1f12, #f4f4f61f)";
const RED: &str = "light-dark(#c2261b, #ff7468)";

/// What an author can say of a platform's button that a box does not take: the look it chooses, and
/// how its caption fits.
pub(crate) const FACE: [&str; 5] = [
    "buttonStyle",
    "-exact-control-size",
    "-exact-corner-style",
    "text-fit",
    "line-clamp",
];

/// What the texts directly in a button take from [`caption`].
pub(crate) const CAPTION: [&str; 6] = [
    "text-fit",
    "line-clamp",
    "white-space",
    "min-width",
    "overflow",
    "text-overflow",
];

/// The rows that the texts of a button take where they have none of their own: how it wants its
/// caption to fit. A box does not pass them on. Such a text is as narrow as its room, and ends with
/// an ellipsis where it is too long for that.
fn caption(attrs: &[&Attr], span: Span) -> Vec<Attr> {
    let said = |name| attrs.iter().rfind(|a| a.name == name).copied().cloned();
    let fits = ["text-fit", "line-clamp", "white-space"].into_iter();
    let mut rows: Vec<_> = fits.filter_map(said).collect();
    if !rows.is_empty() {
        rows.extend(fixed(CUT, span));
    }
    rows
}

const CUT: Rows = &[
    ("min-width", "0"),
    ("overflow", "hidden"),
    ("text-overflow", "ellipsis"),
];

/// What a button whose look is Exact's lowers with.
pub(crate) struct Drawn {
    pub rows: Vec<Attr>,
    /// What its texts take ([`caption`]).
    pub caption: Vec<Attr>,
    /// Its children, where they are not what the author wrote.
    pub children: Option<Vec<Node>>,
}

fn row(name: &str, value: Expr) -> Attr {
    Attr {
        name: name.into(),
        span: value.span(),
        value,
        written: crate::IMPLIED,
    }
}

fn literal_value(value: &str, span: Span) -> Expr {
    match value.parse() {
        Ok(number) => Expr::Number(number, span),
        Err(_) => Expr::Str(value.into(), span),
    }
}

fn fixed(rows: Rows, span: Span) -> impl Iterator<Item = Attr> {
    let made = move |(name, value): &(&str, &str)| row(name, literal_value(value, span));
    rows.iter().map(made)
}

fn entry(sheet: Sheet, word: Option<&str>) -> Rows {
    let named = sheet.iter().find(|(name, _)| Some(*name) == word);
    named.unwrap_or(&sheet[sheet.len() - 1]).1
}

/// Adds the rows of `sheet` for the word that `said` holds, by its `key`. Where the app chooses the
/// word while it runs, each row is that choice.
fn add(
    out: &mut Vec<Attr>,
    sheet: Sheet,
    said: Option<&Attr>,
    key: fn(&str) -> &str,
    span: Span,
) -> Result<(), LowerError> {
    let said = match said.map(|a| &a.value) {
        None => return Ok(out.extend(fixed(entry(sheet, None), span))),
        Some(Expr::Str(word, _)) => {
            return Ok(out.extend(fixed(entry(sheet, Some(key(word))), span)));
        }
        Some(said) => said,
    };
    let mut names: Vec<&str> = Vec::new();
    for (name, _) in sheet.iter().flat_map(|(_, rows)| *rows) {
        if !names.contains(name) {
            names.push(name);
        }
    }
    for name in names {
        // An entry without this row leaves what stands there.
        let under = out.iter().rfind(|a| a.name == name);
        let under = under.map_or(Expr::None(span), |a| a.value.clone());
        let mut chosen = false;
        let mut of = |word: Option<&str>| {
            let found = entry(sheet, word).iter().find(|(n, _)| *n == name);
            chosen |= found.is_some();
            found.map_or_else(|| under.clone(), |(_, value)| literal_value(value, span))
        };
        let mut value = said.clone();
        result_arms(&mut value, true, &mut |arm| {
            *arm = match &*arm {
                Expr::Str(word, _) => of(Some(key(word))),
                Expr::None(_) => of(None),
                computed => sheet.iter().fold(of(None), |other, (word, _)| {
                    let same = Expr::Binary(
                        BinOp::Eq,
                        Box::new(computed.clone()),
                        Box::new(Expr::Str((*word).into(), span)),
                        span,
                    );
                    let this = Box::new(of(Some(word)));
                    Expr::Ternary(Box::new(same), this, Box::new(other), span)
                }),
            };
            Ok(())
        })?;
        if chosen {
            out.push(row(name, value));
        }
    }
    Ok(())
}

/// Moves what is in the button to the side that `align` names: along a row, and across a column.
fn to_side(
    rows: &mut Vec<Attr>,
    align: &Attr,
    direction: Option<&Attr>,
    span: Span,
) -> Result<(), LowerError> {
    let mut side = Vec::new();
    add(&mut side, SIDES, Some(align), |word| word, span)?;
    let Some(side) = side.pop() else {
        return Ok(());
    };
    for (name, is_column) in [("justify-content", false), ("align-items", true)] {
        let of = |column| match column == is_column {
            true => side.value.clone(),
            false => literal_value("center", span),
        };
        let mut value = direction.map_or(Expr::None(span), |a| a.value.clone());
        result_arms(&mut value, true, &mut |arm| {
            *arm = match &*arm {
                Expr::Str(word, _) => of(word.starts_with("column")),
                _ => of(false),
            };
            Ok(())
        })?;
        rows.retain(|a| a.name != name);
        rows.push(row(name, value));
    }
    Ok(())
}

/// The look of a `buttonStyle` on a platform that has glass.
fn glass_look(style: &str) -> &str {
    let style = exact_kernel_style::generated::button_style(style);
    style.map_or("ua", |style| style.look)
}

/// The same on the others.
fn look(style: &str) -> &str {
    match glass_look(style) {
        "glass" => "ua",
        "glass-fill" => "fill",
        look => look,
    }
}

/// These two for a button that is filled only while it is on.
fn glass_look_off(style: &str) -> &str {
    match glass_look(style) {
        "fill" => "soft",
        "glass-fill" => "glass",
        look => look,
    }
}

fn look_off(style: &str) -> &str {
    match look(style) {
        "fill" => "soft",
        look => look,
    }
}

fn clear(style: &str) -> &str {
    if style.contains("clear") {
        "clear"
    } else {
        ""
    }
}

/// Whether a button is only a command of a selection's menu or a keyboard shortcut.
pub(crate) fn takes_no_box(a: &Attr) -> bool {
    let only = |place: &str| matches!(place, "selection only" | "shortcut only");
    a.name == "-exact-menu" && matches!(&a.value, Expr::Str(place, _) if only(place))
}

/// Whether a text is the second line of a button, which is not a label.
pub(crate) fn is_subtitle(attrs: &[Attr]) -> bool {
    let (name, size) = SUBTITLE[0];
    let same = |a: &Attr| matches!(&a.value, Expr::Str(value, _) if value == size);
    attrs
        .iter()
        .any(|a| !a.written && a.name == name && same(a))
}

/// Two texts in a column are a title and a smaller line under it.
fn with_subtitle(attrs: &[&Attr], children: &[Node]) -> Option<Vec<Node>> {
    use crate::headings::texts;
    fn mark(nodes: &mut [Node], mut before: usize) {
        for node in nodes {
            let here = texts(std::slice::from_ref(node));
            if let Node::Element { attrs, span, .. } = node {
                if here == 1 && before == 1 {
                    attrs.splice(0..0, fixed(SUBTITLE, *span));
                }
            } else {
                let lists = node.child_lists_mut().into_iter();
                lists.for_each(|list| mark(list, before));
            }
            before += here;
        }
    }
    let direction = attrs.iter().rfind(|a| a.name == "flex-direction")?;
    let column = matches!(&direction.value, Expr::Str(v, _) if v == "column");
    (column && texts(children) == 2).then(|| {
        let mut children = children.to_vec();
        mark(&mut children, 0);
        children
    })
}

impl Lowerer<'_> {
    /// Whether the platform presents what stands here, and so draws the buttons in it: an alert, or
    /// a bar of UIKit or AppKit.
    pub(crate) fn platform_presents(&self) -> bool {
        use crate::routes::NavPlace;
        let route = matches!(self.nav_place, NavPlace::InRoute { .. });
        let header = matches!(
            self.nav_place,
            NavPlace::InRoute {
                in_toolbar: true,
                ..
            }
        );
        let bar = match self.cx.shortcut_platform {
            Some("ios") => header || route && self.in_bottom_toolbar,
            Some("macos") => header || self.in_window_toolbar,
            _ => false,
        };
        bar || self.menu_parent == Some(crate::menu_rows::Parent::Alert)
    }

    /// A button whose look is not the author's own.
    pub(crate) fn drawn_button(
        &self,
        attrs: &[&Attr],
        children: &[Node],
        span: Span,
    ) -> Result<Drawn, LowerError> {
        let said = |name: &str| attrs.iter().rfind(|a| a.name == name).copied();
        let mut around = self.inherited_styles.iter().flatten();
        let segment = around.any(|a| a.name == IN_TRACK);
        let mut rows: Vec<_> = fixed(BUTTON, span).collect();
        let size = self.resolved_size("button", said(sizing::SIZE), &self.inherited_styles)?;
        let sizes = if segment { SEGMENT_SIZES } else { SIZES };
        add(&mut rows, sizes, size.as_ref(), |size| size, span)?;
        self.follow_text_size(&mut rows, span)?;
        if let Some(corner) = said("-exact-corner-style") {
            add(&mut rows, CORNERS, Some(corner), |corner| corner, span)?;
        }
        if let Some(align) = said("text-align") {
            to_side(&mut rows, align, said("flex-direction"), span)?;
        }
        let style = said("buttonStyle");
        // The app has a menu's items drawn by the platform.
        let item =
            |a: &Attr| matches!(&a.value, Expr::Str(role, _) if role.starts_with("menuitem"));
        let mut states = ["aria-pressed", "aria-checked", "aria-selected"].into_iter();
        let on = states.any(|name| said(name).is_some()) && !said("role").is_some_and(item);
        let destructive =
            said("destructive").is_some_and(|a| !matches!(a.value, Expr::Bool(false, _)));
        let platform = self.cx.shortcut_platform;
        let has_glass = matches!(platform, Some("ios" | "macos"));
        let key = match (has_glass, on) {
            (true, false) => glass_look,
            (true, true) => glass_look_off,
            (false, false) => look,
            (false, true) => look_off,
        };
        if segment {
            rows.extend(fixed(SEGMENT, span));
        } else {
            add(&mut rows, LOOKS, style, key, span)?;
            let glass = rows.iter().any(|a| a.name == "backgroundMaterial");
            let glass = |rows| fixed(if glass { rows } else { &[] }, span);
            if has_glass {
                add(&mut rows, CLEAR, style, clear, span)?;
            }
            if on {
                rows.retain(|a| !a.name.starts_with(":disabled"));
                rows.extend(fixed(ON, span).chain(glass(GLASS_ON)));
            }
            if destructive {
                add(&mut rows, DESTRUCTIVE, style, key, span)?;
            }
            let filled_or_chosen = style.is_some_and(|a| match &a.value {
                Expr::Str(style, _) => destructive && key(style).ends_with("fill"),
                _ => true,
            });
            if on || filled_or_chosen {
                rows.retain(|a| !a.name.starts_with(":hover") && !a.name.starts_with(":active"));
                rows.extend(fixed(TOUCHED, span));
            }
            // UIKit's glass answers a finger itself.
            if platform == Some("ios") {
                rows.retain(|a| a.name != "-exact-press-opacity");
            }
        }
        // That state is the cell's.
        if self.row_depth == 1 {
            rows.retain(|a| !a.name.starts_with(":hover"));
        }
        let children = with_subtitle(attrs, children);
        if children.is_some() {
            rows.push(row("gap", Expr::Number(0., span)));
        }
        Ok(Drawn {
            rows,
            caption: caption(attrs, span),
            children,
        })
    }

    /// Has the letters grow with the reader's text size on a platform that has one, and the lines with
    /// the letters.
    fn follow_text_size(&self, rows: &mut Vec<Attr>, span: Span) -> Result<(), LowerError> {
        let size = rows.iter_mut().rfind(|a| a.name == "font-size");
        let size = &mut size.expect("a row of each size").value;
        let mut line = size.clone();
        let points = |arm: &Expr| match arm {
            Expr::Str(size, _) => size.trim_end_matches("px").parse::<f64>().ok(),
            _ => None,
        };
        result_arms(&mut line, true, &mut |arm| {
            if let Some(points) = points(arm) {
                *arm = Expr::Number(LINE / points, span);
            }
            Ok(())
        })?;
        let platform = self.cx.shortcut_platform;
        result_arms(size, true, &mut |arm| {
            if let Some(points) = points(arm) {
                let size = match platform {
                    Some("ios") => format!("-exact-scaled({points}px, -exact-body)"),
                    // There a `rem` is 16 px until the reader changes it.
                    Some("android") => format!("{}rem", points / 16.),
                    _ => return Ok(()),
                };
                *arm = Expr::Str(size.into(), span);
            }
            Ok(())
        })?;
        rows.push(row("line-height", line));
        Ok(())
    }

    /// The rows of a row whose tabs or radio buttons are one control: a track, with the chosen one
    /// raised in it. They touch, hold only a title or a symbol, and say nothing of their looks.
    pub(crate) fn track(
        &self,
        tag: &str,
        attrs: &[&Attr],
        children: &[Node],
        span: Span,
    ) -> Result<Option<Vec<Attr>>, LowerError> {
        let said = |name: &str| {
            attrs
                .iter()
                .rfind(|a| a.name == name)
                .and_then(|a| match &a.value {
                    Expr::Str(value, _) => Some(&**value),
                    _ => None,
                })
        };
        let (item, faces): (_, &[_]) = match said("role") {
            Some("tablist") => ("tab", &[(1, 0)]),
            Some("radiogroup") => ("radio", &[(1, 0), (0, 1)]),
            _ => return Ok(None),
        };
        let row = tag == "row"
            && said("aria-orientation") != Some("vertical")
            && attrs
                .iter()
                .all(|a| sizing::plain_segment(a) && a.name != "flex-direction")
            && !self.platform_presents();
        let mut plain = |rows: &[&Attr], children: &[Node]| {
            let own = |a: &&Attr| matches!(&*a.name, "buttonStyle" | "-exact-corner-style");
            let held = crate::controls::face_counts(self, children, false).ok()?;
            let plain = !rows.iter().any(own) && held.iter().all(|face| faces.contains(face));
            plain.then_some(())
        };
        if !row || self.segment_count(children, item, &mut plain).unwrap_or(0) < 2 {
            return Ok(None);
        }
        let size = attrs.iter().rfind(|a| a.name == sizing::SIZE).copied();
        let size = self.resolved_size(tag, size, &self.inherited_styles)?;
        let mut rows = Vec::new();
        add(&mut rows, SIZES, size.as_ref(), |size| size, span)?;
        rows.retain(|a| a.name == "border-radius");
        rows.extend(fixed(TRACK, span));
        Ok(Some(rows))
    }
}
