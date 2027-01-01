//! What each node carries, for a comparison with the current engine's properties.
use super::*;
use exact_core::scene_delta::{
    columns::{Set, Value},
    Properties, Text,
};

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// Cache this with the displayed exit before the mount goes away. Match it
    /// only against active departures in this session and under the same parent.
    #[cfg(not(exact_core_no_std))]
    pub fn exit_address(&self, node: u32, generation: u32) -> Option<Vec<u8>> {
        let (session, slot) = self.shown_node(node, generation)?;
        let (_, site) = self.view.sites.site(session.core(), slot)?;
        Some(exit_address(session.core(), slot, site.declaration))
    }

    /// The session's journal lines, for a comparison of what each engine journals.
    #[doc(hidden)]
    pub fn journal_lines(&self) -> Vec<String> {
        self.journal_since(&mut 0)
    }
    /// The lines since `read`, which moves to the journal's end. A new session starts a new journal.
    #[doc(hidden)]
    pub fn journal_since(&self, read: &mut usize) -> Vec<String> {
        let session = self.session.as_ref();
        let journal = session.map_or(&[][..], |session| session.journal());
        let start = core::mem::replace(read, journal.len());
        journal.get(start..).unwrap_or(journal).to_vec()
    }
    /// A hint's size and, for growing editors, its line height in logical pixels.
    /// A zero line height lets the font supply its normal metrics.
    #[cfg(exact_native)]
    pub fn placeholder_metrics(&self, node: u32, growing: bool) -> Option<(u8, f32)> {
        let reader = self.session.as_ref()?.reader();
        let id = self
            .view
            .numbers
            .id(node)
            .or_else(|| reader.resolve(node))?;
        let row = reader.get(id)?;
        let set = row.properties.carried()?;
        let size = column_text(set.as_ref(), PropId::Dataset)?
            .with_str(exact_core_plan::native_tables::placeholder_size)?;
        let pitch = row
            .layout
            .filter(|_| growing)
            .and_then(|layout| layout.text.start.line_height(f32::from(size)));
        Some((size, pitch.unwrap_or_default()))
    }

    pub(super) fn properties(&self, node: u32) -> Option<exact_core::scene_delta::Properties> {
        let reader = self.session.as_ref()?.reader();
        let id = self
            .view
            .numbers
            .id(node)
            .or_else(|| reader.resolve(node))?;
        Some(reader.get(id)?.properties)
    }

    /// The attributes of [`WidgetFacts`] on a node. The engine writes the position and the
    /// size on the row that it wraps around each item of a virtualized list.
    #[cfg(not(exact_core_no_std))]
    pub fn widget_facts(&self, node: u32) -> Option<WidgetFacts> {
        WidgetFacts::read(self.properties(node)?.carried()?.as_ref())
    }

    /// Whether the lines of an element run from right to left.
    #[cfg(any(not(exact_core_product), target_os = "linux"))]
    pub fn is_rtl(&self, node: u32) -> bool {
        let reader = self.session.as_ref().map(|session| session.reader());
        reader.is_some_and(|reader| {
            let id = self.view.numbers.id(node).or_else(|| reader.resolve(node));
            let layout = id.and_then(|id| reader.get(id)?.layout);
            layout.is_some_and(|l| l.direction() == exact_core_plan::Direction::Rtl)
        })
    }

    /// The name that ties a mounted node to its place in another layout (LLP 1013.000).
    pub fn shared_element(&self, node: u32) -> Option<String> {
        owned_text(&self.properties(node)?, PropId::SharedElement)
    }

    /// The carried columns of the node a host numbers `node`: each property ordinal and
    /// its value written as the kernel's property value of that kind is.
    #[doc(hidden)]
    pub fn carried(&self, node: u32) -> Vec<(u16, String)> {
        let Some(set) = self.properties(node).and_then(|props| props.carried()) else {
            return vec![];
        };
        let shown = |value: &Value| match value {
            Value::Str(s) => s.try_string().unwrap_or_default(),
            Value::Bool(b) => b.to_string(),
            Value::Int(n) => n.to_string(),
            Value::Float(bits) => format!("{:?}", f64::from_bits(*bits)),
        };
        (set.rows().iter())
            .map(|(column, value)| (*column, shown(value)))
            .collect()
    }
}

pub(super) fn column_text(set: &dyn Set, key: PropId) -> Option<&Text> {
    match set.get(key as u16)? {
        Value::Str(text) => Some(text),
        _ => None,
    }
}

/// The arguments are part of the document identity. JSON occupies one line,
/// even when an argument or the source contains a newline.
#[cfg(exact_reader_fetch)]
pub(super) fn reader_source(set: &dyn Set, src: &Text) -> Result<String, exact_core::CoreFault> {
    let Some(args) = column_text(set, PropId::NativeViewProps) else {
        return src.try_string();
    };
    let mut text = args.try_string()?;
    text.push('\n');
    text += &src.try_string()?;
    Ok(text)
}

/// The finite number that a property holds.
#[cfg(any(
    test,
    not(exact_core_product),
    not(exact_core_no_std),
    exact_native,
    exact_scroll_clip,
    feature = "form-controls"
))]
pub(super) fn number(set: &dyn Set, key: PropId) -> Option<f64> {
    match set.get(key as u16)? {
        Value::Int(n) => Some(*n as f64),
        Value::Float(bits) => Some(f64::from_bits(*bits)).filter(|n| n.is_finite()),
        _ => None,
    }
}

/// What the `aria-` attributes of an app's own list, tree or grid say about one element
/// (LLP 1172.015 E2). A place is 0 where the author wrote none. A total can be 0, and is -1
/// where the author does not know it.
#[cfg(any(exact_access_sets, not(exact_core_no_std)))]
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WidgetFacts {
    pub position: i32,
    pub size: Option<i32>,
    pub rows: Option<i32>,
    pub columns: Option<i32>,
    pub row: i32,
    pub column: i32,
    pub multiselectable: Option<bool>,
    pub read_only: Option<bool>,
    pub role_description: Option<String>,
    /// Only for a window whose host has no native scene.
    #[cfg(not(exact_core_no_std))]
    pub spin: Option<Box<SpinFacts>>,
}

#[cfg(any(exact_access_sets, not(exact_core_no_std)))]
impl WidgetFacts {
    /// None when the element has none of the attributes.
    pub(super) fn read(set: &dyn Set) -> Option<Self> {
        let total = |key| number(set, key).map(|n| n as i32);
        let place = |key| total(key).unwrap_or(0);
        let flag = |key| match set.get(key as u16)? {
            Value::Bool(on) => Some(*on),
            Value::Str(text) => text.with_str(|word| match word {
                "true" => Some(true),
                "false" => Some(false),
                _ => None,
            }),
            _ => None,
        };
        let facts = Self {
            position: place(PropId::AccessibilityPosInSet),
            size: total(PropId::AccessibilitySetSize),
            rows: total(PropId::AccessibilityRowCount),
            columns: total(PropId::AccessibilityColCount),
            row: place(PropId::AccessibilityRowIndex),
            column: place(PropId::AccessibilityColIndex),
            multiselectable: flag(PropId::AccessibilityMultiSelectable),
            read_only: flag(PropId::AccessibilityReadOnly),
            role_description: column_text(set, PropId::AccessibilityRoleDescription)
                .and_then(|text| text.try_string().ok())
                .filter(|text| !text.trim().is_empty()),
            #[cfg(not(exact_core_no_std))]
            spin: None,
        };
        (facts != Self::default()).then_some(facts)
    }
}

/// The role that HTML gives a part of a `table`.
#[cfg(exact_access_sets)]
pub(super) fn table_role(tag: &str) -> Option<exact_scene::Role> {
    use exact_scene::Role;
    Some(match tag {
        "table" => Role::Table,
        "tr" => Role::Row,
        "th" => Role::Columnheader,
        "td" => Role::Cell,
        _ => return None,
    })
}

/// Whether an element is a dialog, and whether it is a popover.
#[cfg(all(
    not(exact_core_no_std),
    any(
        exact_point_reads,
        not(exact_core_product),
        all(
            not(exact_native),
            any(
                feature = "pointer-events",
                all(exact_pointer_capture, any(exact_host_appkit, exact_pointer_events))
            )
        )
    )
))]
pub(super) fn top_layer(row: &TextNode) -> [bool; 2] {
    let tag = row.properties.string(StringProperty::SemanticTag);
    let popover = owned_text(&row.properties, PropId::Popover);
    [tag.is_some_and(|tag| tag == "dialog"), popover.is_some()]
}

pub(super) fn owned_text(props: &Properties, key: PropId) -> Option<String> {
    column_text(props.carried()?.as_ref(), key)?
        .try_string()
        .ok()
}

/// One representation in an authored drag assertion (LLP 1263.003 D1).
#[cfg(all(feature = "development", not(exact_core_no_std)))]
pub enum Offered {
    /// A public text format or a local type and its exact data.
    Value(String, String),
    /// A bundled file path and its requested export name.
    File(String, String),
}

#[cfg(all(feature = "development", not(exact_core_no_std)))]
impl CoreEngine {
    /// Read the published properties without starting a lift or consulting a provider.
    pub fn offered(&self, node: u32) -> Result<Vec<Offered>, String> {
        let props = self
            .properties(node)
            .ok_or("drag source is no longer mounted")?;
        let Some(offer) = crate::transfer::offer(&props)? else {
            return Ok(Vec::new());
        };
        let [a, b, c, d, e] = [
            offer.plain_end,
            offer.html_end,
            offer.type_end,
            offer.data_end,
            offer.assets_end,
        ]
        .map(|n| n as usize);
        let text = &offer.payload;
        if offer.files {
            return Ok(text[d..e]
                .lines()
                .zip(text[e..].lines())
                .map(|(p, n)| Offered::File(p.into(), n.into()))
                .collect());
        }
        Ok([
            ("text/plain", &text[..a]),
            ("text/html", &text[a..b]),
            (&text[b..c], &text[c..d]),
        ]
        .into_iter()
        .filter(|(k, v)| !k.is_empty() && (!v.is_empty() || k.starts_with("x-exact/")))
        .map(|(k, v)| Offered::Value(k.into(), v.into()))
        .collect())
    }
}

/// The native button's stacking policy is read only in a product with carried columns.
pub(super) fn button_policy(properties: &Properties) -> bool {
    button_policy_in(properties.carried().as_deref())
}

pub(super) fn button_policy_in(set: Option<&dyn Set>) -> bool {
    let Some(set) = set else {
        return false;
    };
    let Some(style) = column_text(set, PropId::ButtonStyle) else {
        return false;
    };
    let disabled = matches!(set.get(PropId::Disabled as u16), Some(Value::Bool(true)));
    style.with_str(|word| exact_schema::paint_order::button_policy(word, disabled))
}

/// An HTML rule separates native menu sections (LLP 1245.000 S4, LLP 1253.001 D1).
#[cfg(exact_native)]
pub(super) fn separator_role(
    kind: exact_scene::Kind,
    row: &exact_core::scene_delta::TextNode,
    core: &exact_core::CoreSession,
) -> Option<u32> {
    use exact_scene::Role;
    if !(cfg!(exact_host_appkit) || crate::native::UIKIT_BAR_MENUS)
        || kind != exact_scene::Kind::Box
        || row.properties.string(StringProperty::SemanticTag)? != "hr"
    {
        return None;
    }
    if !cfg!(exact_host_appkit) {
        let reader = core.reader();
        let mut parent = reader.get(row.layout?.parent?)?;
        // A section's rules separate the rows of its menu.
        if parent.properties.role() == Some(Role::Group as u32) {
            parent = reader.get(parent.layout?.parent?)?;
        }
        if parent.properties.role() != Some(Role::Menu as u32) {
            return None;
        }
    }
    Some(Role::Separator as u32)
}

#[cfg(any(test, exact_native))]
mod media;
#[cfg(exact_native)]
pub(super) use media::publish_media;

#[cfg(any(not(exact_core_product), exact_native, feature = "form-controls"))]
mod ranges;
#[cfg(any(not(exact_core_product), exact_native, feature = "form-controls"))]
pub(super) use ranges::*;

#[cfg(any(exact_native, not(exact_core_no_std)))]
mod payloads;
#[cfg(any(exact_native, not(exact_core_no_std)))]
pub(super) use payloads::*;

#[cfg(not(exact_core_no_std))]
mod spin;
#[cfg(not(exact_core_no_std))]
pub use spin::{spin_to, SpinFacts};

#[cfg(any(exact_native, not(exact_core_no_std)))]
pub(super) fn style_index(set: Option<&dyn Set>, key: PropId, names: &[&str]) -> u32 {
    set.and_then(|s| column_text(s, key))
        .and_then(|text| text.with_str(|name| names.iter().position(|&s| s == name)))
        .map_or(0, |index| (index + 1) as u32)
}

#[cfg(any(exact_native, not(exact_core_no_std)))]
pub(crate) fn spacing(value: exact_core::style_ir::StyleValue) -> Option<f32> {
    use exact_core::style_ir::StyleValue;
    match value {
        StyleValue::Length(units) => Some((units as f32 / 64.0).max(0.0)),
        StyleValue::Points(bits) => {
            let px = f32::from_bits(bits);
            (px.is_finite() && px >= 0.0).then_some(px)
        }
        // What layout puts between two boxes that are not text.
        StyleValue::SYSTEM_GAP if exact_core::style_ir::SYSTEM_SPACING => {
            Some(exact_schema::spacing::BETWEEN_BOXES)
        }
        _ => None,
    }
}

/// The authored padding of box `id` in points, from its top edge clockwise. A calculation has
/// the points that layout gave it.
#[cfg(any(exact_native, not(exact_core_no_std)))]
pub(crate) fn padding(
    style: &exact_core::style_ir::ComputedStyle,
    layout: Option<&dyn exact_core::layout_seam::LayoutDriver>,
    id: exact_core::SlotId,
) -> [Option<f32>; 4] {
    core::array::from_fn(|edge| {
        spacing(style.padding[edge]).or_else(|| {
            style.padding[edge].math_input()?;
            Some(layout?.scroll_padding(id).0[edge] as f32 / 64.)
        })
    })
}

#[cfg(exact_native)]
mod material;
#[cfg(exact_native)]
pub(super) use material::*;

/// Carried `PropId::AccessibilityKeyShortcuts` string (`Table::Shortcut`, `LLP 1258.001` D2).
#[cfg(any(exact_shortcuts, all(exact_native, exact_host_appkit)))]
pub(super) fn shortcut_prop(properties: &Properties) -> Option<String> {
    owned_text(properties, PropId::AccessibilityKeyShortcuts).filter(|v| !v.trim().is_empty())
}

#[cfg(exact_native)]
pub(super) fn uses_reorder(uses: &exact_core_plan::Counts) -> bool {
    uses.contains_key("handlers.event.reorderdrop")
        || uses.contains_key("prop.reorderFor")
        || uses.contains_key("prop.reorderGroup")
}

#[cfg(exact_native)]
impl<const SELECT: u32> crate::publication::Sites<SELECT> {
    /// Refresh rows exist only for scrollers with an authored pull handler or spinner state.
    pub(super) fn publish_refresh(
        &self,
        sides: &mut exact_scene::Sides,
        node: u32,
        kind: exact_scene::Kind,
        declaration: u32,
        properties: &Properties,
    ) {
        if !self.refresh || kind != exact_scene::Kind::Scroll {
            return;
        }
        let has_handler = declaration != exact_core_plan::lists::VIEW
            && self
                .plan
                .node(exact_plan::NodesId(declaration))
                .handlers
                .iter()
                .any(|id| self.plan.handler(id).event == exact_plan::EventKind::Refresh);
        let carried = properties.carried();
        let refreshing_prop = carried
            .as_ref()
            .and_then(|set| set.get(PropId::Refreshing as u16));
        if !has_handler && refreshing_prop.is_none() {
            return;
        }
        let refreshing = matches!(refreshing_prop, Some(Value::Bool(true)));
        let flags = u32::from(refreshing) | (u32::from(has_handler) << 1);
        crate::publication::side(sides, exact_scene::Refresh::new(node, flags));
    }
}

#[cfg(all(exact_native, exact_box_transforms))]
fn box_list(p: &exact_core_plan::paint::PaintInputs<'_>) -> Option<(u32, [f32; 6])> {
    use exact_core_plan::paint::BoxMatrix;
    if let Some(list) = p.transform_list {
        return Some(match list.matrix {
            BoxMatrix::Affine(m) => (1, m.map(f32::from_bits)),
            BoxMatrix::Tilt {
                about_x,
                degrees,
                inverse,
            } => (
                if about_x { 3 } else { 2 },
                [degrees, inverse, 0, 0, 0, 0].map(f32::from_bits),
            ),
        });
    }
    p.animations
        .iter()
        .flat_map(|entries| entries.iter())
        .any(|a| !a.transforms.is_empty())
        .then_some((1, [1., 0., 0., 1., 0., 0.]))
}

/// An identity transform still needs a row when it carries a presentation policy.
#[cfg(exact_native)]
pub(super) fn transform_row(
    node: u32,
    paint: Option<&exact_core_plan::paint::PaintInputs<'_>>,
    policy: exact_core_plan::presentation::Presentation,
) -> Option<exact_scene::Transform> {
    let [scale, scale_y] = paint
        .and_then(|p| p.scale)
        .filter(|factors| factors.iter().all(|n| n.is_finite()))
        .unwrap_or([1.0; 2]);
    let [mut tx, mut ty] = paint.and_then(|p| p.translate).unwrap_or_default();
    let mut policy = policy;
    if let Some(paint) = paint {
        // Keep the same policy and keys. The next change starts at the model
        // value reached during direct manipulation, including a reversal.
        if let Some(list) = paint.transition {
            list.apply(&mut policy);
        }
        if paint.skip_transition[0] {
            // Distinguish none from a zero-duration linear transition.
            let disabled = exact_scene::TransitionTiming {
                curve: u32::MAX,
                ..Default::default()
            };
            policy.timing = [disabled; 4];
            policy.background = disabled;
            policy.rotate = disabled;
        }
        if let Some(duration) = paint.layout_duration {
            policy.layout.duration = duration;
        }
        if paint.skip_transition[1] {
            policy.layout = Default::default();
        }
    }
    let [mut tx_pct, mut ty_pct] = paint.and_then(|p| p.translate_percent).unwrap_or_default();
    #[cfg(exact_box_transforms)]
    let list = paint.and_then(box_list);
    let pivot = paint.and_then(|p| p.scale_origin);
    #[cfg(exact_box_transforms)]
    let pivot = pivot.filter(|_| list.is_none());
    // Scaling around P with a centre-anchored layer adds (P - centre) * (1 - scale).
    #[cfg(exact_android_canvas)]
    if let Some(pivot) = pivot {
        // The canvas resolves percentages in the box that it shows, so only the scale moves the
        // row. It runs the offset on the clock of the scale.
        [tx, ty, tx_pct, ty_pct] = pivot_offset(pivot, [scale, scale_y]);
        policy.transitions &= !4;
        if policy.transitions & 1 != 0 {
            policy.transitions |= 4;
            policy.timing[2] = policy.timing[0];
        }
    }
    #[cfg(not(exact_android_canvas))]
    if let Some(pivot) = pivot {
        tx += pivot.at[0] * (1. - scale);
        if policy.transitions & 9 == 8 {
            // The new scale applies immediately, even to the first frame of a height transition.
            // Keep the part that depends on the displayed height separate from the fixed offset.
            ty += pivot.length[1] * (1. - scale_y);
            ty_pct += pivot.percent[1] * (1. - scale_y);
        } else {
            ty += pivot.at[1] * (1. - scale_y);
        }
        // Recomputing the pivot on resize is not a translate transition. The pivot follows the
        // clock of the scale or of the height.
        policy.transitions &= !4;
        if policy.transitions & 9 != 0 {
            policy.transitions |= 32;
        }
    }
    let tz = paint.and_then(|p| p.translate_z).unwrap_or(0.0);
    let [tx, ty, tx_pct, ty_pct, tz] =
        [tx, ty, tx_pct, ty_pct, tz].map(|v| if v.is_finite() { v } else { 0.0 });
    let ([axis_x, axis_y, axis_z], angle) = paint
        .and_then(|p| p.rotation)
        .map(exact_core_plan::paint::Rotation::transform)
        .unwrap_or(exact_core_plan::paint::IDENTITY_ROTATION);
    #[cfg(exact_box_transforms)]
    let has_list = list.is_some();
    #[cfg(not(exact_box_transforms))]
    let has_list = false;
    if [tx, ty, tx_pct, ty_pct, tz, angle] == [0.0; 6]
        && [scale, scale_y] == [1.0; 2]
        && !has_list
        && !policy.styled()
    {
        return None;
    }
    #[cfg_attr(not(exact_box_transforms), allow(unused_mut))]
    let mut row = exact_scene::Transform::new(
        node,
        tx,
        ty,
        tx_pct,
        ty_pct,
        tz,
        scale,
        scale_y,
        angle,
        axis_x,
        axis_y,
        axis_z,
        policy.continuous.into(),
        policy.touch,
        policy.transitions,
        policy.timing[0],
        policy.timing[1],
        policy.timing[2],
        policy.timing[3],
        policy.layout,
        policy.rotate,
        policy.background,
    );
    #[cfg(exact_box_transforms)]
    if let Some((kind, matrix)) = list {
        row.has_list = kind;
        row.matrix = matrix;
        [row.pivot_x, row.pivot_y] = paint.and_then(|p| p.scale_origin).unwrap_or_default().at;
    }
    Some(row)
}

/// Only non-default styles or hidden edges need a presenter (LLP 1172.002 E7).
#[cfg(exact_native)]
pub(super) fn scroll_edge_row(
    node: u32,
    paint: Option<&exact_core_plan::paint::PaintInputs<'_>>,
) -> Option<exact_scene::ScrollEdge> {
    let paint = paint?;
    let (effect, soft, hard) =
        exact_schema::ScrollEdgeEffect::unpack_style(paint.scroll_edge_effect);
    let hidden = u32::from(paint.scroll_edge_hidden);
    (effect | soft | hard | hidden != 0)
        .then(|| exact_scene::ScrollEdge::new(node, effect, soft, hard, hidden))
}

/// Tactile press feedback (`press_opacity`, `press_opacity_to`, `press_scale`,
/// `press_background_color`) projected onto `Table::PressFeedback`. Returns `None` when
/// every press property is absent or at its resting default.
#[cfg(exact_native)]
pub(super) fn press_feedback_row(
    node: u32,
    paint: Option<&exact_core_plan::paint::PaintInputs<'_>>,
) -> Option<exact_scene::PressFeedback> {
    use exact_scene::motion::press_flag;
    let paint = paint?;
    let (mut flags, mut opacity, mut scale) = (0u32, 1.0, 1.0);
    if let Some(abs) = paint.press_opacity_to.filter(|v| v.is_finite()) {
        flags |= press_flag::HAS_OPACITY | press_flag::OPACITY_ABSOLUTE;
        opacity = abs.clamp(0.0, 1.0);
    } else if let Some(mul) = paint
        .press_opacity
        .filter(|v| exact_core_plan::paint::press_opacity_active(*v))
    {
        flags |= press_flag::HAS_OPACITY;
        opacity = mul.clamp(0.0, 1.0);
    }
    // A child's scale replaces its own, so 1 can be a change.
    if let Some(s) = paint.press_scale.filter(|v| {
        exact_core_plan::paint::press_scale_active(*v)
            || paint.press_owner.is_some() && v.is_finite()
    }) {
        flags |= press_flag::HAS_SCALE;
        scale = s;
    }
    let (bg_light, bg_dark) = match paint.press_background_color {
        Some([l, d]) => {
            flags |= press_flag::HAS_BG;
            (l, d)
        }
        None => (0, 0),
    };
    (flags != 0)
        .then(|| exact_scene::PressFeedback::new(node, opacity, scale, bg_light, bg_dark, flags))
}

/// The translation, as lengths and percentages of the box, that keeps `pivot` still at `factors`.
#[cfg(all(exact_native, exact_android_canvas))]
fn pivot_offset(
    pivot: exact_core_plan::paint::ScaleOrigin,
    [scale, scale_y]: [f32; 2],
) -> [f32; 4] {
    let ([x, y], [x_pct, y_pct]) = (pivot.length, pivot.percent);
    let (by_x, by_y) = (1. - scale, 1. - scale_y);
    [x * by_x, y * by_y, x_pct * by_x, y_pct * by_y]
}

/// A declaration can occur under several nested keys and component uses. The
/// region address already includes their types, lengths and duplicate ordinals.
#[cfg(any(exact_native, not(exact_core_no_std)))]
pub(super) fn exit_address(
    core: &exact_core::CoreSession,
    slot: exact_core::SlotId,
    declaration: u32,
) -> Vec<u8> {
    let mut address = declaration.to_le_bytes().to_vec();
    if let Some(exact_core::keyed::Scalar::Utf8(path)) =
        core.repeated_row(slot).and_then(|row| row.key(0))
    {
        address.extend_from_slice(path.as_bytes());
    }
    address
}

/// Resolved CSS keyframe animations (`animation` and `-exact-exit-animation`) projected onto
/// `Table::KeyframeAnim` via the `EXKA` wire format.
#[cfg(exact_native)]
pub(super) fn keyframe_anim_row(
    node: u32,
    address: impl FnOnce() -> Option<Vec<u8>>,
    paint: Option<&exact_core_plan::paint::PaintInputs<'_>>,
) -> Result<Option<(exact_scene::KeyframeAnim, String)>, String> {
    use exact_core_plan::paint::{AnimEasing, AnimEntry};
    use exact_scene::motion::{
        anim_flag, encode_base64_addressed, WireAnim, WireEasing, WireStop, WireTimeline,
    };
    let Some(paint) = paint else {
        return Ok(None);
    };
    let [enter, exit] = &paint.animations;
    let t = &paint.timeline;
    #[cfg(exact_view_timelines)]
    let view = (t.view_name != 0).then(|| exact_scene::motion::WireViewSource {
        name: t.view_name,
        horizontal: t.view_horizontal,
        inset: t.view_inset.0,
        percent_mask: t.view_inset.1,
    });
    #[cfg(not(exact_view_timelines))]
    let view: Option<exact_scene::motion::WireViewSource> = None;
    let timeline = (view.is_some()
        || t.source != 0
        || !t.scope.is_empty()
        || t.consumer != 0 && !enter.is_empty())
    .then(|| {
        let (range, percent_mask) = t.range.unwrap_or(([0., 100.], 3));
        WireTimeline {
            #[cfg(exact_view_timelines)]
            view,
            source: t.source,
            horizontal: t.horizontal,
            drag: t.drag,
            scope: t.scope.to_vec(),
            consumer: t.consumer,
            range,
            percent_mask,
        }
    });
    if enter.is_empty() && exit.is_empty() && timeline.is_none() {
        return Ok(None);
    }
    if !exact_scene::motion::KEYFRAME_WIRE {
        return Err("KeyframeAnim needs keyframes or a timeline in the product links".into());
    }
    let map_easing = |e: &AnimEasing| match e {
        &AnimEasing::Steps { count, position } => WireEasing::Steps { count, position },
        AnimEasing::Linear => WireEasing::Linear,
        AnimEasing::Ease => WireEasing::Ease,
        AnimEasing::EaseIn => WireEasing::EaseIn,
        AnimEasing::EaseOut => WireEasing::EaseOut,
        AnimEasing::EaseInOut => WireEasing::EaseInOut,
        AnimEasing::CubicBezier([x1, y1, x2, y2]) => WireEasing::CubicBezier {
            x1: f32::from_bits(*x1),
            y1: f32::from_bits(*y1),
            x2: f32::from_bits(*x2),
            y2: f32::from_bits(*y2),
        },
        AnimEasing::PiecewiseLinear(stops) => WireEasing::PiecewiseLinear(
            stops
                .iter()
                .map(|&[i, o]| (f32::from_bits(i), f32::from_bits(o)))
                .collect(),
        ),
    };
    #[cfg(exact_android_canvas)]
    let pivot = paint.scale_origin;
    #[cfg(all(exact_android_canvas, exact_box_transforms))]
    let pivot = pivot.filter(|_| box_list(paint).is_none());
    let map_entries = |slice: &[AnimEntry]| -> Vec<WireAnim> {
        slice
            .iter()
            .map(|e| WireAnim {
                #[cfg(exact_box_transforms)]
                transform_stops: e.transform_stops,
                #[cfg(exact_box_transforms)]
                transforms: e
                    .samples(paint.transform_list.map(|list| list.text.as_ref()))
                    .iter()
                    .map(|s| s.map(f32::from_bits))
                    .collect(),
                name: e.name.as_ref().into(),
                duration_ms: f32::from_bits(e.duration_ms),
                delay_ms: f32::from_bits(e.delay_ms),
                iterations: f32::from_bits(e.iterations),
                infinite: e.infinite,
                paused: e.paused,
                direction: e.direction,
                fill_mode: e.fill_mode,
                easing: map_easing(&e.easing),
                stops: e
                    .stops
                    .iter()
                    .map(|s| WireStop {
                        offset: f32::from_bits(s.offset),
                        easing: s.easing.as_ref().map(map_easing),
                        opacity: s.opacity.map(f32::from_bits),
                        // A list already carries the pivot. Only a standalone scale needs the offset.
                        #[cfg(exact_android_canvas)]
                        translate: match (pivot, s.scale) {
                            (Some(pivot), Some(factors)) => {
                                Some(pivot_offset(pivot, factors.map(f32::from_bits)))
                            }
                            _ => s.translate.map(|t| t.map(f32::from_bits)),
                        },
                        #[cfg(not(exact_android_canvas))]
                        translate: s.translate.map(|t| t.map(f32::from_bits)),
                        scale: s.scale.map(|factors| factors.map(f32::from_bits)),
                        rotate: s.rotate.map(f32::from_bits),
                        background: s.background,
                    })
                    .collect(),
            })
            .collect()
    };
    let enter_wire = map_entries(enter);
    let exit_wire = map_entries(exit);
    let start = paint.animation_start.filter(|_| !enter_wire.is_empty());
    let flags = u32::from(!enter_wire.is_empty()) * anim_flag::HAS_ENTER
        | u32::from(!exit_wire.is_empty()) * anim_flag::HAS_EXIT
        | u32::from(start.is_some()) * anim_flag::HAS_START;
    let address = if exit_wire.is_empty() {
        None
    } else {
        address()
    };
    let wire = encode_base64_addressed(
        &enter_wire,
        &exit_wire,
        timeline.as_ref(),
        address.as_deref(),
    )
    .map_err(|e| format!("node {node} keyframe animation wire encoding failed: {e}"))?;
    let row = exact_scene::KeyframeAnim::new(node, flags, start.unwrap_or_default());
    Ok(Some((row, wire)))
}

#[cfg(all(exact_native, any(exact_host_appkit, exact_pointer_events)))]
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum PointerListeners {
    Direct,
    #[cfg(exact_pointer_capture)]
    Capture,
}

#[cfg(all(exact_native, any(exact_host_appkit, exact_pointer_events)))]
pub(super) fn uses_pointer(uses: &exact_core_plan::Counts) -> Option<PointerListeners> {
    #[cfg(exact_pointer_capture)]
    if uses.contains_key("handlers.event.pointerdowncapture") {
        return Some(PointerListeners::Capture);
    }
    [
        "style.cursor",
        "handlers.event.pointerdown",
        "handlers.event.pointermove",
        "handlers.event.pointerup",
        "handlers.event.pointercancel",
        "handlers.event.dblclick",
        "handlers.event.wheel",
        "handlers.event.historyswipe",
    ]
    .iter()
    .any(|key| uses.contains_key(*key))
    .then_some(PointerListeners::Direct)
}

#[cfg(all(exact_native, exact_host_appkit))]
pub(super) fn keyboard_hints(
    carried: &dyn Set,
    node: u32,
    role: u32,
    sides: &mut exact_scene::Sides,
) -> Result<(), exact_core::CoreFault> {
    let get = |id: PropId| carried.get(id as u16);
    let (rank, explicit) = match get(PropId::TabIndex) {
        Some(Value::Int(rank)) => (*rank, 1),
        _ => (0, 0),
    };
    let retain = matches!(get(PropId::RetainFocus), Some(Value::Bool(true)));
    let activation = match get(PropId::ReturnPresses) {
        Some(Value::Str(policy)) => policy.with_str(|word| match word {
            "descendants" => 2,
            "none" => 1,
            _ => 0,
        }),
        _ => 0,
    };
    let search = crate::native::search_control(Some(carried));
    let flags = explicit | (u32::from(search) << 5) | (u32::from(retain) << 1) | (activation << 2);
    #[cfg(exact_mac_alert_quit)]
    let flags = flags
        | match get(PropId::PreventsAppTermination) {
            Some(Value::Bool(false)) => 1 << 7,
            Some(Value::Bool(true)) => 2 << 7,
            _ => 0,
        };
    #[cfg(exact_mac_first_click)]
    let flags = flags
        | (u32::from(matches!(
            get(PropId::AcceptsFirstClick),
            Some(Value::Bool(false))
        )) << 4);
    #[cfg(exact_mac_key_groups)]
    let flags = {
        let vertical = matches!(get(PropId::AccessibilityOrientation), Some(Value::Str(way))
            if way.with_str(|way| way.eq_ignore_ascii_case("vertical")));
        let toolbar = role == exact_scene::Role::Toolbar as u32;
        flags | (u32::from(vertical && toolbar) << 6)
    };
    #[cfg(not(exact_mac_key_groups))]
    let _ = role;
    let hints = exact_scene::KeyboardHints::new(node, flags, rank);
    #[cfg(exact_mac_type_select)]
    if let Some(reading) =
        column_text(carried, PropId::TypeSelect).filter(|s| !s.with_str(str::is_empty))
    {
        crate::publication::insert(sides, hints, reading.try_string()?);
        return Ok(());
    }
    if flags != 0 {
        crate::publication::side(sides, hints);
    }
    Ok(())
}

#[cfg(all(exact_native, any(exact_host_appkit, exact_pointer_events)))]
pub(super) fn pointer_target(
    plan: &exact_plan::Plan,
    site: exact_core_plan::Site,
    node: u32,
    cursor: exact_schema::Cursor,
    pressable: bool,
    sides: &mut exact_scene::Sides,
) {
    use exact_plan::{EventKind, NodesId};
    if site.declaration == exact_core_plan::lists::VIEW {
        return;
    }
    let item = plan.node(NodesId(site.declaration));
    let mut flags = [0u32; 5];
    for id in item.handlers.iter() {
        match plan.handler(id).event {
            EventKind::Pointerdown => flags[0] |= 1,
            #[cfg(exact_pointer_capture)]
            EventKind::Pointerdowncapture => flags[0] |= 2,
            EventKind::Pointermove => flags[1] = 1,
            EventKind::Pointerup | EventKind::Pointercancel => flags[2] |= 1,
            // A pressed element hears its double-click after the press.
            EventKind::Dblclick if cfg!(exact_host_appkit) && !pressable => flags[2] |= 2,
            EventKind::Wheel => {
                let veto = exact_core_plan::wheel_consumption(plan, plan.handler(id).action)
                    .expect("conditional wheel veto refused at admission");
                flags[3] = 1 + u32::from(veto);
            }
            EventKind::Historyswipe => flags[4] = 1,
            _ => {}
        }
    }
    let cursor = match cursor {
        exact_schema::Cursor::Auto => "",
        _ => cursor.name(),
    };
    let [down, motion, up, wheel, history] = flags;
    if down | motion | up | wheel | history != 0 || !cursor.is_empty() {
        let row = exact_scene::PointerTarget::new(node, down, motion, up, wheel, 0, 0);
        crate::publication::insert(sides, row, cursor.into());
    }
}

#[cfg(exact_inline_atoms)]
pub(crate) mod atoms;
#[cfg(exact_markdown_runs)]
pub(crate) mod markdown;

#[cfg(not(any(exact_core_no_std, exact_no_markdown)))]
pub(super) fn markdown_pieces(text: &str, transform: u8) -> Vec<exact_markdown::Piece> {
    let mut pieces = exact_markdown::pieces(text);
    transform_pieces(&mut pieces, transform);
    pieces
}

/// The size, weight, family and slant of a piece in a text that has these.
#[cfg(all(
    any(exact_markdown_runs, feature = "markdown-pieces", target_os = "linux"),
    not(any(exact_core_no_std, exact_no_markdown))
))]
pub(super) fn piece_face(
    piece: &exact_markdown::Piece,
    (size, weight, family, slant): (f32, u16, u16, u8),
) -> (f32, u16, u16, u8) {
    (
        // Match the minimum point size in resolveMacFont.
        (size * piece.scale).max(1.0),
        if piece.weight == 0 {
            weight
        } else {
            piece.weight
        },
        if piece.mono { 6 } else { family },
        if piece.italic { 1 } else { slant },
    )
}

/// Applies `text-transform` to the words that a reader shows. The source keeps its references,
/// its syntax and its addresses.
#[cfg(not(any(exact_core_no_std, exact_no_markdown)))]
fn transform_pieces(pieces: &mut [exact_markdown::Piece], transform: u8) {
    use exact_core::style_ir::apply_text_transform;
    if transform == 0 {
        return;
    }
    // A word can go on in the next piece, so the pieces are read as one text. A pill is no part
    // of the words beside it.
    for run in pieces.chunk_by_mut(|a, b| a.atom.is_none() && b.atom.is_none()) {
        let source: String = run.iter().map(|piece| &*piece.text).collect();
        let shown = apply_text_transform(&source, transform);
        let (mut word, mut at) = (String::new(), 0);
        for piece in run {
            // The words after a piece can change its letters, but not their length.
            let start = apply_text_transform(&word, transform).len();
            word.push_str(&piece.text);
            let end = at + apply_text_transform(&word, transform).len() - start;
            piece.text = shown[at..end].into();
            at = end;
            // The last letter or digit says whether a word goes on after it.
            let kept = word.rfind(char::is_alphanumeric).unwrap_or(0);
            word.drain(..kept);
        }
    }
}

#[cfg(not(any(exact_core_no_std, exact_no_markdown)))]
pub(super) fn markdown_text(text: &str, transform: u8) -> String {
    markdown_pieces(text, transform)
        .into_iter()
        .map(|p| p.text)
        .collect()
}

#[cfg(all(exact_native, not(any(exact_core_no_std, exact_no_markdown))))]
pub(super) fn publish_markdown_links(
    sides: &mut exact_scene::Sides,
    node: u32,
    properties: &Properties,
    pieces: &[exact_markdown::Piece],
) {
    use std::fmt::Write;
    if !properties.carried().is_some_and(|set| {
        column_text(set.as_ref(), PropId::Dataset)
            .is_some_and(|dataset| dataset.with_str(exact_core_plan::presentation::markdown_links))
    }) {
        return;
    }
    let mut links = String::new();
    let mut start = 0;
    for piece in pieces {
        let length = piece.text.encode_utf16().count();
        let href = &piece.href;
        if length > 0 && web_link(href) {
            writeln!(links, "{start}:{length}:{href}").unwrap();
        }
        start += length;
    }
    if !links.is_empty() {
        crate::publication::insert(sides, exact_scene::ParagraphLinks::new(node), links);
    }
}

#[cfg(all(
    any(exact_native, feature = "markdown-pieces"),
    not(any(exact_core_no_std, exact_no_markdown))
))]
pub(super) fn web_link(href: &str) -> bool {
    let Some((scheme, rest)) = href.split_once("://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    (scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http"))
        && !authority.is_empty()
        && !authority.contains('@')
        && !href
            .chars()
            .any(|c| c == '\\' || c.is_control() || c.is_whitespace())
}

pub(super) fn markdown_in(set: Option<&dyn Set>) -> bool {
    set.is_some_and(|set| {
        column_text(set, PropId::Markup)
            .is_some_and(|s| s.with_str(|m| m.eq_ignore_ascii_case("markdown")))
    })
}

/// Carried `PropId::Target` string on a link node (`LLP 1212.002` D3).
pub(super) fn target_prop(properties: &Properties) -> Option<String> {
    match properties.carried()?.get(PropId::Target as u16) {
        Some(Value::Str(s)) => s.try_string().ok(),
        #[cfg(all(exact_native, exact_host_appkit))]
        None if shortcut_prop(properties)
            .as_deref()
            .is_some_and(exact_core_plan::native_tables::appkit_settings_shortcut) =>
        {
            Some("settings".into())
        }
        _ => None,
    }
}

pub(super) fn control_is(
    properties: Option<&exact_core::scene_delta::Properties>,
    fallback: Option<&str>,
    kind: &str,
) -> bool {
    let set = properties.and_then(|p| p.carried());
    match set.as_deref().and_then(|s| column_text(s, PropId::Type)) {
        Some(s) => s.with_str(|value| value.eq_ignore_ascii_case(kind)),
        None => fallback.is_some_and(|value| value.eq_ignore_ascii_case(kind)),
    }
}

#[cfg(not(exact_core_no_std))]
pub(super) fn dialog_command_of<const DATA: bool, const SELECT: u32>(
    session: &exact_core_plan::Session<DATA, SELECT>,
    id: exact_core::SlotId,
) -> Option<(String, String)> {
    let props = session.reader().get(id)?.properties;
    let cmd = owned_text(&props, PropId::Command)?;
    let target = owned_text(&props, PropId::Commandfor)?;
    (!cmd.is_empty() && !target.is_empty()).then_some((cmd, target))
}

#[cfg(not(exact_core_no_std))]
pub(super) fn run_dialog_command_button<const DATA: bool, const SELECT: u32>(
    session: &mut exact_core_plan::Session<DATA, SELECT>,
    command: &str,
    target_id: &str,
) -> exact_engine_api::Verdict {
    let reader = session.reader();
    let found = (0..reader.len()).any(|i| {
        reader.node_at(i).is_some_and(|row| {
            row.properties
                .string(exact_core::scene_delta::StringProperty::Id)
                .is_some_and(|id| id == target_id)
        })
    });
    if !found {
        return exact_engine_api::Verdict::CommitRefused;
    }
    match command {
        "show-modal" => session.open_modal(target_id),
        "close" | "request-close" => {
            session.close_modal(target_id);
        }
        _ => return exact_engine_api::Verdict::CommitRefused,
    }
    exact_engine_api::Verdict::Accepted
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// Where the node a host numbers `node` comes from in the plan, for a comparison that
    /// holds two engines' nodes to one place: the declaration that made it and, for a node
    /// a region mounted, its row's key, which is its address in the region's render. A
    /// generic method no product calls, so no product holds it.
    #[doc(hidden)]
    pub fn place(&self, node: u32) -> Option<(u32, Option<String>)> {
        let session = self.session.as_ref()?;
        let id = self
            .view
            .numbers
            .id(node)
            .or_else(|| session.reader().resolve(node))?;
        let core = session.core();
        let (_, site) = self.view.sites.site(core, id)?;
        let key = core.repeated_row(id).and_then(|row| match row.key(0) {
            Some(exact_core::keyed::Scalar::Utf8(key)) => Some(key.clone()),
            _ => None,
        });
        Some((site.declaration, key))
    }
}

#[cfg(any(exact_canvas_images, exact_box_edges, not(exact_core_no_std)))]
pub(crate) fn image_edges(
    row: &exact_core::scene_delta::TextNode,
) -> Result<u32, exact_core::CoreFault> {
    let Some(set) = row.properties.carried() else {
        return Ok(0);
    };
    let Some(text) = column_text(set.as_ref(), PropId::SafeAreaExtend) else {
        return Ok(0);
    };
    let dir = if row
        .layout
        .is_some_and(|l| l.direction() == exact_core_plan::Direction::Rtl)
    {
        exact_schema::Direction::Rtl
    } else {
        exact_schema::Direction::Ltr
    };
    Ok(dir.image_edges(&text.try_string()?).unwrap_or_default())
}

#[cfg(any(exact_canvas_images, not(exact_core_no_std)))]
#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) enum ImageLoading {
    #[default]
    Normal,
    Lazy,
    CacheOnly,
}

#[cfg(any(exact_canvas_images, not(exact_core_no_std)))]
impl ImageLoading {
    pub fn read(set: Option<&dyn Set>) -> Self {
        let Some(text) = set.and_then(|s| column_text(s, PropId::Loading)) else {
            return Self::Normal;
        };
        text.with_str(|s| {
            if s.eq_ignore_ascii_case("lazy") {
                Self::Lazy
            } else if s.eq_ignore_ascii_case("only-if-cached") {
                Self::CacheOnly
            } else {
                Self::Normal
            }
        })
    }

    // Image events identify a request by generation, kind and unmodified source.
    pub fn kind(self, kind: u32) -> u32 {
        if kind == 0 && self == Self::CacheOnly {
            3
        } else {
            kind
        }
    }
}

/// Computes the scaled `fraction * 1e6` state word for `Kind::Progress` nodes.
pub(crate) fn progress_valued_state(
    props: &Properties,
) -> Result<Option<u32>, exact_core::CoreFault> {
    let Some(value) = props.owned(exact_core::scene_delta::StringProperty::Value)? else {
        return Ok(None);
    };
    let number = |s: &str| s.trim().parse::<f32>().ok().filter(|v| v.is_finite());
    let value = number(&value);
    let max = owned_text(props, PropId::Max)
        .as_deref()
        .and_then(number)
        .filter(|m| *m > 0.)
        .unwrap_or(1.);
    let fraction = value.unwrap_or(0.).clamp(0., max) / max;
    Ok(Some((f64::from(fraction * 1e6) + 0.5) as u32))
}

#[cfg(any(exact_mac_combobox, exact_choice_keys))]
pub(super) fn publish_combo_reference(
    sides: &mut exact_scene::Sides,
    node: u32,
    kind: exact_scene::Kind,
    role: u32,
    props: &Properties,
) -> Result<(), exact_core::CoreFault> {
    use exact_scene::{ComboReference, Kind, Role};
    let group = matches!(Role::of(role), Some(Role::Listbox | Role::Tree));
    let field = kind == Kind::Field && role == Role::Combobox as u32;
    let controls = owned_text(props, PropId::AccessibilityControls);
    let active = (group || field)
        .then(|| owned_text(props, PropId::AccessibilityActiveDescendant))
        .flatten();
    let id = if group || role == Role::Option as u32 && cfg!(exact_mac_combobox) {
        props.owned(StringProperty::Id)?
    } else {
        None
    };
    if field || id.is_some() || controls.is_some() || active.is_some() {
        let mut names = id.unwrap_or_default();
        names.push('\0');
        names.push_str(controls.as_deref().unwrap_or_default());
        if field || active.is_some() {
            names.push('\0');
            names.push_str(active.as_deref().unwrap_or_default());
        }
        crate::publication::insert(sides, ComboReference::new(node), names);
    }
    Ok(())
}

/// The text of a meter: the text it already has, else a nonempty `aria-valuetext`.
#[cfg(any(test, exact_mac_meter))]
pub(super) fn meter_text(
    text: Option<String>,
    set: Option<&dyn Set>,
) -> Result<Option<String>, exact_core::CoreFault> {
    if text.is_some() {
        return Ok(text);
    }
    set.and_then(|set| column_text(set, PropId::AccessibilityValueText))
        .filter(|words| !words.with_str(str::is_empty))
        .map(|words| words.try_string())
        .transpose()
}

#[cfg(test)]
mod cursor_tests;
#[cfg(all(test, exact_native))]
mod material_tests;
#[cfg(test)]
mod meter_tests;

/// Apple hosts that show a title and speak a description keep them in the same
/// row, separated by a NUL. A description alone starts with the separator.
#[cfg(any(exact_native, exact_advisory))]
pub(super) fn advisory(
    kind: exact_scene::Kind,
    role: u32,
    set: Option<&dyn Set>,
) -> Result<Option<String>, exact_core::CoreFault> {
    let text = |id| {
        set.and_then(|s| column_text(s, id))
            .filter(|value| !value.with_str(str::is_empty))
            .map(|value| value.try_string())
            .transpose()
    };
    let hint = if cfg!(exact_advisory) && speaks_hint(kind, role) {
        text(PropId::AccessibilityHint)?
    } else {
        None
    };
    if cfg!(all(
        exact_advisory,
        not(any(exact_host_appkit, exact_pointer_titles))
    )) {
        return Ok(hint);
    }
    let title = text(PropId::Title)?;
    Ok(match hint {
        Some(hint) => Some(title.unwrap_or_default() + "\0" + &hint),
        None => title,
    })
}

#[cfg(any(exact_native, exact_advisory))]
fn speaks_hint(kind: exact_scene::Kind, role: u32) -> bool {
    use exact_scene::{Kind, Role};
    cfg!(exact_host_appkit)
        || kind != Kind::NativeView
            && (cfg!(exact_android_canvas)
                || matches!(
                    kind,
                    Kind::Button | Kind::Pressable | Kind::Field | Kind::Switch
                )
                || role == Role::Link as u32
                || role == Role::Image as u32)
}

#[cfg(all(exact_access_options, not(exact_host_appkit)))]
pub(super) fn places_touch(set: &dyn Set) -> bool {
    [
        PropId::AccessibilityActivationPoint,
        PropId::AccessibilityDragPoints,
        PropId::AccessibilityDropPoints,
    ]
    .into_iter()
    .any(|id| column_text(set, id).is_some())
}

/// What a screen reader takes beside the advice, which it follows: the names for Voice
/// Control, the activation point and named drag locations, then the value of a button. Each
/// point has a share and an offset for each axis. U+0001 stands before each
/// part. A written value has its part even if it is empty, so that a host clears the last one.
#[cfg(exact_access_options)]
pub(super) fn access_options(
    advice: Option<String>,
    set: Option<&dyn Set>,
) -> Result<Option<String>, exact_core::CoreFault> {
    let text = |id| {
        let text = set.and_then(|s| column_text(s, id));
        Ok::<_, exact_core::CoreFault>(
            text.map(|t| t.try_string())
                .transpose()?
                .unwrap_or_default(),
        )
    };
    let labels = text(PropId::AccessibilityInputLabels)?;
    let point = text(PropId::AccessibilityActivationPoint)?;
    let point = exact_schema::activation_point::parse(&point);
    let valued = set.is_some_and(|s| column_text(s, PropId::AccessibilityValue).is_some());
    let drags = text(PropId::AccessibilityDragPoints)?;
    let drops = text(PropId::AccessibilityDropPoints)?;
    let mut locations = [("drag", &drags), ("drop", &drops)]
        .into_iter()
        .flat_map(|(kind, list)| {
            list.split(';')
                .filter_map(exact_schema::activation_point::named)
                .map(move |location| (kind, location))
        })
        .peekable();
    let has_locations = locations.peek().is_some();
    if labels.is_empty() && point.is_none() && !valued && !has_locations {
        return Ok(advice);
    }
    let mut row = advice.unwrap_or_default() + "\u{1}" + &labels;
    if let Some([x, y]) = point {
        row += &format!("\u{1}{} {} {} {}", x.0, x.1, y.0, y.1);
    } else if valued || has_locations {
        row.push('\u{1}');
    }
    // Each named location follows the activation point on its own line.
    for (kind, ([x, y], name)) in locations {
        row += &format!("\n{kind} {} {} {} {} {name}", x.0, x.1, y.0, y.1);
    }
    if valued {
        row.push('\u{1}');
        row += &text(PropId::AccessibilityValue)?;
    }
    Ok(Some(row))
}

/// Whether a control of this kind shows its value as text, in its own `color`.
fn shows_value(kind: exact_scene::Kind) -> bool {
    use exact_scene::Kind;
    matches!(kind, Kind::Field | Kind::Select)
        || (exact_core_plan::COLOR_WELLS && kind == Kind::Color)
        || (cfg!(all(
            exact_native,
            any(not(exact_core_product), exact_date_input)
        )) && matches!(kind, Kind::Date | Kind::Time | Kind::DateTimeLocal))
}

/// Whether an element of this kind draws text in its own `color`.
pub(crate) fn draws_text(kind: exact_scene::Kind) -> bool {
    kind == exact_scene::Kind::Text || shows_value(kind)
}

pub(super) fn display_fields(
    row: &exact_core::scene_delta::TextNode,
    kind: exact_scene::Kind,
) -> Result<exact_core::scene_delta::DisplayFields, exact_core::CoreFault> {
    use exact_scene::Kind;
    let mut fields = row.display_fields(kind == Kind::Text, shows_value(kind))?;
    // An empty bound value can match an option. Only an unbound select defaults
    // to its first enabled option.
    #[cfg(any(not(exact_core_product), exact_select_control))]
    if kind == Kind::Select && fields.text.is_none() {
        fields.text = row.properties.owned(StringProperty::Value)?;
    }
    // The heading row carries the weight of a system face. Hosts resolve any other family
    // from the text style row.
    #[cfg(all(exact_typography, exact_family_headings))]
    if let (Some(_), Some(text), Some(layout)) =
        (fields.heading, &mut fields.typography, row.layout)
    {
        if text.face.family >= 3 {
            text.weight = layout.text.scene_weight(false).into();
        }
    }
    #[cfg(all(exact_native, any(not(exact_core_product), exact_file_input)))]
    if kind == Kind::File {
        if let Some(set) = row.properties.carried() {
            if let Some(accept) = column_text(set.as_ref(), PropId::Accept) {
                fields.text = Some(accept.try_string()?);
            }
        }
        // AppKit keeps a folder under the input's `id`, which follows the accept list after a NUL.
        #[cfg(exact_host_appkit)]
        if let Some(id) = (row.properties.owned(StringProperty::Id)?).filter(|id| !id.is_empty()) {
            fields.text = Some(fields.text.take().unwrap_or_default() + "\0" + &id);
        }
    }
    // The label row of an option carries its value. An accessible name follows it after a NUL.
    if kind == Kind::Text
        && (fields.label.is_none()
            || cfg!(any(
                not(exact_core_product),
                exact_select_control,
                exact_suggestions
            )))
        && row
            .properties
            .string(StringProperty::SemanticTag)
            .is_some_and(|tag| tag == "option")
    {
        let name = fields.label.take().filter(|name| !name.trim().is_empty());
        fields.label = row.properties.owned(StringProperty::Value)?;
        if let Some(name) = name {
            let value = fields.label.take().or_else(|| fields.text.clone());
            fields.label = Some(value.unwrap_or_default() + "\0" + &name);
        }
    }
    Ok(fields)
}
