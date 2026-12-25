//! Native form owners for single-line submit actions.
use crate::{active::events, control_emission::choose, plan::Plan, projection::props};
use exact_core_engine::style_snapshot::SsrOccurrence;
use exact_kernel_style::{NodeType, PropId};
use exact_plan::{ArmsId, ComponentUsesId, EventKind, NodesId};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Role {
    User,
    Password,
}

impl Role {
    pub(crate) fn parameter(self) -> &'static str {
        match self {
            Self::User => "$u",
            Self::Password => "$w",
        }
    }
}

enum Owner {
    Local(String),
    Caller,
}

#[derive(Default)]
pub(crate) struct Logins {
    fields: BTreeMap<usize, (Role, Owner)>,
    arguments: BTreeMap<(ComponentUsesId, Role), Owner>,
    parameters: BTreeSet<(u32, Role)>,
}

#[derive(Clone)]
struct Field {
    site: usize,
    section: Vec<String>,
    calls: Vec<ComponentUsesId>,
}

// Only the first password and last username can pair outside a subtree.
// An ordinary text field contributes nothing. An unrelated password
// consumes the preceding username even when it cannot form a pair.
#[derive(Clone, Default)]
struct Edges {
    password: Option<Field>,
    user: Option<Field>,
}

fn password(plan: &Plan, site: usize) -> bool {
    props::direct(plan, site, PropId::Type).is_some_and(|s| s.eq_ignore_ascii_case("password"))
}

fn field(plan: &Plan, site: usize, node: &exact_plan::NodesRow) -> Option<Edges> {
    let password = password(plan, site);
    let mut tokens = props::direct(plan, site, PropId::Autocomplete)
        .unwrap_or_default()
        .split_ascii_whitespace();
    let role = tokens
        .rfind(|t| !t.eq_ignore_ascii_case("webauthn"))
        .unwrap_or_default();
    let field = || Field {
        site,
        section: tokens.map(str::to_ascii_lowercase).collect(),
        calls: vec![],
    };
    let mut edges = Edges::default();
    let current = role.eq_ignore_ascii_case("current-password");
    if password || current || role.eq_ignore_ascii_case("new-password") {
        edges.password = (password && current && events::form(plan, node)).then(field);
    } else if (role.eq_ignore_ascii_case("username") || role.eq_ignore_ascii_case("email"))
        && !super::textarea(plan, node)
    {
        edges.user = Some(field());
    } else {
        return None;
    }
    Some(edges)
}

impl Logins {
    // The common caller names the form. Nested calls forward that ID
    // without adding their own instance keys to it.
    fn bind(&mut self, plan: &Plan, field: Field, role: Role, mut owner: Owner) {
        for call in field.calls.into_iter().rev() {
            self.parameters
                .insert((plan.component_use(call).def.0, role));
            self.arguments.insert((call, role), owner);
            owner = Owner::Caller;
        }
        self.fields.insert(field.site, (role, owner));
    }

    // Merge in document order within one branch. Summarize each shared
    // body once, then resolve its open ends separately at each call.
    fn collect(
        &mut self,
        plan: &Plan,
        parent: Option<NodesId>,
        arm: Option<ArmsId>,
        bodies: &mut BTreeMap<ArmsId, Option<Edges>>,
    ) -> Option<Edges> {
        let mut parts = Vec::new();
        for (site, node) in plan.nodes_at(parent, arm) {
            let edges = if node.node_type == NodeType::TextInput as u8 {
                field(plan, site, &node)
            } else {
                self.collect(plan, Some(NodesId(site as u32)), arm, bodies)
            };
            if let Some(edges) = edges {
                parts.push((node.order, edges));
            }
        }
        for (index, call) in plan.uses_at(parent, arm) {
            let body = plan.component_def(call.def).arm;
            if !bodies.contains_key(&body) {
                let edges = self.collect(plan, None, Some(body), bodies);
                bodies.insert(body, edges);
            }
            if let Some(mut edges) = bodies[&body].clone() {
                for field in edges.password.iter_mut().chain(&mut edges.user) {
                    field.calls.push(ComponentUsesId(index as u32));
                }
                parts.push((call.order, edges));
            }
        }
        parts.sort_by_key(|part| part.0);
        let mut parts = parts.into_iter();
        let (_, mut edges) = parts.next()?;
        for (_, next) in parts {
            if let (Some(user), Some(password)) = (edges.user, next.password) {
                if user.section == password.section {
                    let name = match password.calls.last() {
                        Some(call) => format!("u{}", call.0),
                        None => password.site.to_string(),
                    };
                    self.bind(plan, user, Role::User, Owner::Local(name.clone()));
                    self.bind(plan, password, Role::Password, Owner::Local(name));
                }
            }
            edges.user = next.user;
        }
        Some(edges)
    }
}

fn logins<'a>(plan: &'a Plan) -> &'a Logins {
    plan.facts.login_forms.get_or_init(|| {
        let mut pairs = Logins::default();
        if !plan.handlers.iter().any(|h| h.event == EventKind::Submit)
            || !plan
                .view_nodes()
                .any(|(site, node)| events::form(plan, &node) && password(plan, site))
        {
            return pairs;
        }
        let mut bodies = BTreeMap::new();
        pairs.collect(plan, None, None, &mut bodies);
        for i in 0..plan.arms.len() {
            let arm = ArmsId(i as u32);
            if !bodies.contains_key(&arm) && crate::regions::included(plan, None, Some(arm)) {
                let edges = pairs.collect(plan, None, Some(arm), &mut bodies);
                bodies.insert(arm, edges);
            }
        }
        pairs
    })
}

/// Whether a generated form owns this field.
pub(crate) fn owns(plan: &Plan, site: usize) -> bool {
    let node = plan.node(NodesId(site as u32));
    events::form(plan, &node) || logins(plan).fields.contains_key(&site)
}

pub(crate) fn parameters<'a>(plan: &'a Plan, def: u32) -> impl Iterator<Item = Role> + 'a {
    let params = &logins(plan).parameters;
    [Role::User, Role::Password]
        .into_iter()
        .filter(move |&role| params.contains(&(def, role)))
}

fn base(fragment: Option<&str>, name: &str) -> String {
    format!("_exact_login_{}@{name}", fragment.unwrap_or_default())
}

fn expression(owner: &Owner, role: Role, fragment: Option<&str>, scoped: bool) -> String {
    match owner {
        Owner::Caller => role.parameter().into(),
        Owner::Local(name) => {
            let id = base(fragment, name);
            let path = if scoped { "+encodeURIComponent(k)" } else { "" };
            format!("'{id}'{path}")
        }
    }
}

pub(crate) fn argument(
    plan: &Plan,
    call: ComponentUsesId,
    role: Role,
    fragment: Option<&str>,
) -> String {
    logins(plan).arguments.get(&(call, role)).map_or_else(
        || "null".into(),
        |owner| expression(owner, role, fragment, true),
    )
}

fn scoped(plan: &Plan, site: usize) -> bool {
    !plan.component_defs.is_empty() || props::idref::repeated_site(plan, site)
}

pub(crate) fn repeated(plan: &Plan) -> bool {
    logins(plan).fields.keys().any(|&site| scoped(plan, site))
}

pub(crate) fn needed(plan: &Plan) -> bool {
    logins(plan)
        .fields
        .keys()
        .any(|&site| crate::focus::reachable(plan, site))
}

pub(crate) const BUTTON: &str = r#"<button type="submit" hidden data-k="submit"></button>"#;

// A form with two text fields needs a default button for implicit submission.
// Keep its synthetic click out of authored presses and allow the default only
// for the password. If the username also submits, its enclosing form
// still carries that action even though the password form owns both inputs.
pub(crate) fn install(embedded: bool) -> String {
    let options = choose(
        embedded,
        "{capture:true,signal:routeEmbedAc.signal}",
        "true",
    );
    let listener = crate::events::compact_script(include_str!("login-click.js"));
    format!("r.addEventListener('click',{listener},{options});")
}

pub(crate) fn split_guard(plan: &Plan) -> String {
    crate::control_emission::optional(needed(plan), || {
        let listener = install(false);
        format!("if(!r._login){{r._login=1;{listener}}}")
    })
}

pub(crate) fn document(
    plan: &Plan,
    page: &mut crate::projection::Page,
    census: &crate::census::Census,
    runner: &exact_core_engine::DevStyleSnapshot,
) {
    if census.native || census.embed.is_some() || !needed(plan) {
        return;
    }
    if !plan.facts.tx_split && !census.split_regions {
        page.cold.login = true;
        return;
    }
    // The first request document supplies the whole continuation, even
    // when its own route has no fields and will lose its activation.
    if census.split_regions && plan.facts.route_arms.is_none() {
        if let Some(arms) = crate::regions::own_selection(plan, runner) {
            let mut route = plan.selection();
            route.facts.route_arms = Some(arms);
            if !needed(&route) {
                return;
            }
        }
    }
    // A deferred route drops its early recorder. Keep the guard ahead of
    // the fields and let later route templates share it on this root.
    let script = [
        "<script>{const s=document.currentScript,r=s.parentNode;",
        &split_guard(plan),
        "s.remove()}</script>",
    ]
    .concat();
    page.html.insert_str(0, &script);
}

pub(crate) fn cold<'a, I: DoubleEndedIterator<Item = SsrOccurrence<'a>>>(
    plan: &Plan,
    site: NodesId,
    census: &crate::census::Census,
    occurrences: impl FnOnce() -> I,
    attrs: &mut String,
) -> Option<String> {
    let pairs = logins(plan);
    let &(role, ref source) = pairs.fields.get(&(site.0 as usize))?;
    let mut path = occurrences();
    let mut owner = source;
    let name = loop {
        match owner {
            Owner::Local(name) => break name,
            Owner::Caller => {
                let SsrOccurrence::Component(call) = path.next_back()? else {
                    return None;
                };
                owner = pairs.arguments.get(&(call, role))?;
            }
        }
    };
    let path = crate::component_factories::qualified_path(plan, path);
    let id = base(census.fragment.as_deref(), name) + &exact_location::encode_uri_component(&path);
    if role == Role::Password {
        Some(id)
    } else {
        attrs.push_str(&format!(" form=\"{id}\""));
        None
    }
}

pub(crate) fn open(html: &mut String, pane: Option<String>, login: Option<&str>, key: String) {
    let mut wrapper = pane
        .filter(|a| !a.is_empty())
        .unwrap_or_else(|| format!(" style=\"{}\"", crate::projection::SUBMIT_FORM_STYLE));
    if let Some(id) = login {
        wrapper.push_str(&format!(" id=\"{id}\""));
    }
    html.push_str(&format!("<form novalidate{wrapper}{key}>"));
}

pub(crate) struct Login {
    id: String,
    optional: bool,
}

impl Login {
    fn attribute(&self, attr: &str) -> String {
        let part = format!("{attr}:{}", self.id);
        if self.optional {
            format!("...{}&&{{{part}}}", self.id)
        } else {
            part
        }
    }
}

pub(crate) fn live(
    plan: &Plan,
    site: usize,
    fragment: Option<&str>,
    attrs: &mut Vec<String>,
) -> Option<Login> {
    let (role, owner) = logins(plan).fields.get(&site)?;
    let login = Login {
        id: expression(owner, *role, fragment, scoped(plan, site)),
        optional: matches!(owner, Owner::Caller),
    };
    if *role == Role::Password {
        Some(login)
    } else {
        attrs.push(login.attribute("form"));
        None
    }
}

pub(crate) fn form_row(
    id: usize,
    row: String,
    pane: Option<Vec<String>>,
    inert: &str,
    login: Option<Login>,
) -> String {
    let mut attrs = pane.map_or_else(
        || format!("style:'{}'", crate::projection::SUBMIT_FORM_STYLE),
        |attrs| attrs.join(","),
    );
    let mut children = row;
    if let Some(owner) = login {
        attrs.push(',');
        attrs.push_str(&owner.attribute("id"));
        let button = "{tag:'button',key:'submit',attrs:{type:'submit',hidden:''},children:[]}";
        if owner.optional {
            children.push_str(&format!(",...({}?[{button}]:[])", owner.id));
        } else {
            children.push(',');
            children.push_str(button);
        }
    }
    format!(
        "{{tag:'form',key:'f{id}'+k,attrs:{{novalidate:'',{attrs}}}{inert},children:[{children}]}}"
    )
}
