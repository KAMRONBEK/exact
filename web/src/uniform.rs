//! Admission and publication of the first Uniform paint region (LLP 1172.023.009).
use crate::diagnostic::{refusal, STATIC};
use crate::plan::{bindings, first_style, scalar_literal, Plan};
use exact_diag::Diagnostic;
use exact_kernel_style::{Color, NodeType, PropId, StyleId};
use exact_plan::{BindingKind, NodesId, Value};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fmt::Write, path::Path};

const FIX: &str =
    "Use a standalone static page with a plain opaque box, or remove `renderer` from app.json";
const SOLID_SCRIPT: &str = include_str!("uniform-fill.js");
const ROUNDED_SCRIPT: &str = concat!(
    include_str!("uniform-coverage.mjs"),
    include_str!("uniform-png.mjs"),
    include_str!("uniform-rounded.js"),
);
const SOLID_CSS: &str = concat!(
    "[data-exact-uniform-fill]>canvas{display:none}",
    "[data-exact-uniform-ready]{position:relative;background-color:transparent!important}",
    "[data-exact-uniform-ready]>canvas{position:absolute;inset:0;display:block;width:100%;height:100%;pointer-events:none}",
    "@media print,(forced-colors:active){",
    "[data-exact-uniform-ready]{background-color:var(--exact-uniform-fill)!important}",
    "[data-exact-uniform-ready]>canvas{display:none}}",
);
pub(crate) const ROUNDED_ATTRIBUTE: &str = "data-exact-uniform-rounded";
const ROUNDED_CSS: &str = concat!(
    "[data-exact-uniform-rounded][data-exact-uniform-ready]{background-color:transparent!important;",
    "border-image:var(--exact-uniform-image) var(--exact-uniform-slice) fill / var(--exact-uniform-radius) stretch}",
    "@media print,(forced-colors:active){[data-exact-uniform-rounded][data-exact-uniform-ready]{",
    "background-color:var(--exact-uniform-fill)!important;border-image:none}}",
);

#[derive(Clone)]
pub(crate) enum Paint {
    Solid(BTreeMap<usize, Color>),
    Rounded,
}

impl Paint {
    pub(crate) fn admit(
        plan: &Plan<'_>,
        manifest: &serde_json::Value,
        map: &contract::SourceMap,
        app: &Path,
        standalone: bool,
        static_page: bool,
    ) -> Result<Option<Self>, Box<Diagnostic>> {
        if manifest["renderer"] != "uniform" {
            return Ok(None);
        }
        if standalone && plan.router.is_some() {
            if plan.view_nodes().any(|(site, _)| rounded_owner(plan, site)) {
                return Ok(Some(Self::Rounded));
            }
            return Err(refusal(
                STATIC,
                "Routed Web Uniform needs a plain rounded background with a native input",
                "Use a rounded row around a native input, or remove `renderer` from app.json",
            )
            .into());
        }
        if !standalone || !static_page || !plan.regions.is_empty() {
            return Err(refusal(
                STATIC,
                "Web Uniform requires an unrouted static document",
                FIX,
            )
            .into());
        }
        let mut fills = BTreeMap::new();
        for (site, node) in plan.view_nodes() {
            match NodeType::from_wire(node.node_type) {
                Some(NodeType::View) => {}
                Some(NodeType::Text | NodeType::TextInput | NodeType::Head) => continue,
                _ => return Err(at("Web Uniform cannot draw this node", site, map, app)),
            }
            let Some(fill) = first_style(plan, &node, StyleId::BackgroundColor) else {
                continue;
            };
            let color = scalar_literal(plan, fill.expr)
                .and_then(|value| Color::parse_hex(value.as_str()?))
                .filter(|color| color.a() == 255);
            let plain = node.parent.is_some()
                && node.handlers.len == 0
                && plan
                    .nodes_at(Some(NodesId(site as u32)), node.arm)
                    .next()
                    .is_none()
                && bindings(plan, &node).all(|binding| match binding.kind {
                    BindingKind::Style => {
                        [StyleId::Width, StyleId::Height, StyleId::BackgroundColor]
                            .iter()
                            .any(|id| binding.id == *id as u16)
                    }
                    BindingKind::Prop => binding.id == PropId::TestId as u16,
                });
            let sized = [StyleId::Width, StyleId::Height].into_iter().all(|id| {
                first_style(plan, &node, id)
                    .and_then(|binding| scalar_literal(plan, binding.expr))
                    .is_some_and(positive_length)
            });
            let Some(color) = color.filter(|_| plain && sized) else {
                return Err(at(
                    "Web Uniform needs an empty, fixed-size box with an opaque hex fill",
                    site,
                    map,
                    app,
                ));
            };
            fills.insert(site, color);
        }
        if fills.is_empty() {
            return Err(refusal(STATIC, "Web Uniform needs an opaque box to paint", FIX).into());
        }
        Ok(Some(Self::Solid(fills)))
    }

    pub(crate) fn routed(&self) -> bool {
        matches!(self, Self::Rounded)
    }

    pub(crate) fn rounded(&self, plan: &Plan<'_>, site: usize) -> bool {
        self.routed() && rounded_owner(plan, site)
    }

    pub(crate) fn mark(&self, plan: &Plan<'_>, site: usize, attrs: &mut String) -> bool {
        if self.rounded(plan, site) {
            write!(attrs, " {ROUNDED_ATTRIBUTE}=\"\"").expect("writing into a string");
            return true;
        }
        let Self::Solid(fills) = self else {
            return false;
        };
        let Some(color) = fills.get(&site) else {
            return false;
        };
        write!(attrs, " data-exact-uniform-fill=\"#{:06x}\"", color.0 >> 8)
            .expect("writing into a string");
        true
    }

    pub(crate) fn assets(
        &self,
        files: &mut BTreeMap<String, Vec<u8>>,
        initial_owner: bool,
    ) -> (String, String) {
        let (css, script, attributes) = match self {
            Self::Solid(_) => (SOLID_CSS, SOLID_SCRIPT, ""),
            Self::Rounded => (ROUNDED_CSS, ROUNDED_SCRIPT, " data-exact-uniform-style"),
        };
        let hash = format!("{:x}", Sha256::digest(script));
        let name = format!("assets/uniform.{}.mjs", &hash[..12]);
        files
            .entry(name.clone())
            .or_insert_with(|| script.as_bytes().to_vec());
        let mut head = format!("<style{attributes}>{css}</style>");
        if initial_owner && self.routed() {
            write!(
                head,
                r#"<link rel="preload" as="script" crossorigin fetchpriority="low" href="/{name}">"#
            )
            .expect("writing into a string");
        }
        (
            head,
            format!("<script type=\"module\" src=\"/{name}\"></script>"),
        )
    }
}

fn rounded_owner(plan: &Plan<'_>, site: usize) -> bool {
    use StyleId::*;
    let id = NodesId(site as u32);
    let node = plan.node(id);
    if node.node_type != NodeType::View as u8 || node.handlers.len != 0 {
        return false;
    }
    let literal = |style| {
        first_style(plan, &node, style).and_then(|binding| scalar_literal(plan, binding.expr))
    };
    let Some(radius) = literal(BorderRadiusTopLeft) else {
        return false;
    };
    if literal(BackgroundColor).is_none()
        || [
            BorderRadiusTopRight,
            BorderRadiusBottomRight,
            BorderRadiusBottomLeft,
        ]
        .into_iter()
        .any(|corner| literal(corner).as_ref() != Some(&radius))
        || !plan
            .nodes_at(Some(id), node.arm)
            .any(|(_, child)| child.node_type == NodeType::TextInput as u8)
    {
        return false;
    }
    bindings(plan, &node).all(|binding| match binding.kind {
        BindingKind::Prop => binding.id == PropId::TestId as u16,
        BindingKind::Style => matches!(
            StyleId::from_bit(binding.id.into()),
            Some(
                Width
                    | Height
                    | PaddingTop
                    | PaddingRight
                    | PaddingBottom
                    | PaddingLeft
                    | FlexDirection
                    | Display
                    | AlignItems
                    | RowGap
                    | ColumnGap
                    | TextColor
                    | BackgroundColor
                    | BorderRadiusTopLeft
                    | BorderRadiusTopRight
                    | BorderRadiusBottomRight
                    | BorderRadiusBottomLeft
            )
        ),
    })
}

fn positive_length(value: Value) -> bool {
    let length = match value {
        Value::Number(length) => Some(length),
        value => value
            .as_str()
            .and_then(|text| text.strip_suffix("px")?.parse().ok()),
    };
    length.is_some_and(|length: f64| length.is_finite() && length > 0.)
}

fn at(message: &str, site: usize, map: &contract::SourceMap, app: &Path) -> Box<Diagnostic> {
    let mut diagnostic = refusal(STATIC, message, FIX);
    diagnostic.range = crate::provenance::range(map, site, app).ok();
    diagnostic.into()
}
