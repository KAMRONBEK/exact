//! Navigation projection and development inspection read the same live facts.
use exact_core::{
    scene_delta::{columns::Value, StringProperty, TextNode},
    style_ir::Display,
};
use exact_core_plan::Site;
use exact_plan::Plan;
use exact_schema::{bars::fact, NodeType, PropId};

pub(crate) fn search_control(columns: Option<&dyn exact_core::scene_delta::columns::Set>) -> bool {
    columns.is_some_and(
        |c| matches!(c.get(PropId::ToolbarPlacement as u16), Some(Value::Str(s)) if *s == "search"),
    )
}

#[cfg_attr(not(exact_native), allow(dead_code))]
pub(super) struct BarNode {
    pub facts: u32,
    pub role: Option<String>,
    pub bar: Option<String>,
    pub disabled: bool,
    pub node_type: NodeType,
    pub search_control: bool,
}

pub(super) fn read(row: &TextNode, site: Site, plan: &Plan) -> Result<BarNode, String> {
    let props_read = &row.properties;
    let owned = |key| props_read.owned(key).map_err(|e| format!("{e:?}"));
    let role = owned(StringProperty::RoleTokens)?;
    let semantic_tag = owned(StringProperty::SemanticTag)?;
    let has_href = props_read
        .string(StringProperty::Href)
        .is_some_and(|s| !s.with_str(str::is_empty));
    let bar = owned(StringProperty::NavigationBar)?;
    let disabled = props_read
        .carried()
        .is_some_and(|c| matches!(c.get(PropId::Disabled as u16), Some(Value::Bool(true))));
    let has_popover = props_read
        .carried()
        .is_some_and(|c| c.get(PropId::Popover as u16).is_some());
    let opens = props_read.carried().is_some_and(|c| {
        matches!(c.get(PropId::Popovertarget as u16), Some(Value::Str(s)) if !s.with_str(str::is_empty))
            || matches!(c.get(PropId::Commandfor as u16), Some(Value::Str(s)) if !s.with_str(str::is_empty))
    });
    let node_type = if site.hidden {
        NodeType::View
    } else {
        NodeType::from_wire(site.node_type).expect("admitted node kind")
    };
    let search_control = search_control(props_read.carried().as_deref());
    let facts = fact::from_attrs(fact::BarAttrs {
        node_type: Some(node_type),
        role: role.as_deref(),
        heading_level: props_read.heading_level().map(i64::from),
        control_type: Some(site.control(plan).unwrap_or("text")),
        semantic_tag: semantic_tag.as_deref(),
        has_href,
        has_popover,
        id: None,
        navigation_bar: bar.as_deref(),
        display_none: row.layout.is_some_and(|l| l.display == Display::None),
        authored_appearance_none: row.layout.is_some_and(|l| l.appearance & 0x0b == 10),
        disabled,
        press: site.press,
        opens: opens || search_control,
        back: None,
    });
    Ok(BarNode {
        facts,
        role,
        bar,
        disabled,
        node_type,
        search_control,
    })
}
