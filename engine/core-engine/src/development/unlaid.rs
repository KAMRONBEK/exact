//! What a test without a host cannot run or measure, named where the app writes it.
use super::*;
use exact_core::style_ir::{Align, StyleValue};
use exact_core_plan::{AdmissionSite, BindingKey, Links};
use exact_plan::{ModulesRow, StrId};
use exact_schema::StyleId;

/// A construct that the test ignores and that can move boxes.
#[derive(Debug)]
pub(super) struct Unlaid {
    /// The declarations that set it. Empty when admission names none.
    nodes: BTreeSet<u32>,
    text: String,
}

fn style(key: &str) -> Option<StyleId> {
    let key = key.strip_prefix("value.").unwrap_or(key);
    StyleId::from_name(key.strip_prefix("style.")?)
}

/// The key of a refused package call, which admission counts under several.
const CALLS: &str = "modules";

/// The construct as the app writes it, or as Exact names it where the app writes no such word.
fn written(key: &str) -> String {
    let name = key.strip_prefix("value.").unwrap_or(key);
    let kinds = [
        ("style.", ""),
        ("prop.", ""),
        ("command.", ""),
        ("stdlib.", ""),
        ("handlers.event.", " event"),
    ];
    let Some((name, kind)) = kinds
        .iter()
        .find_map(|(prefix, kind)| Some((name.strip_prefix(prefix)?, kind)))
    else {
        return match key.starts_with("list.") {
            true => "`list`".into(),
            false => format!("a construct that Exact names `{key}`"),
        };
    };
    // Admission names an overload after the command, as in `openURL.reply`.
    const OVERLOADS: [&str; 5] = [".reply", ".page", ".window", ".direction", ".text"];
    let overload = OVERLOADS.iter().find_map(|end| name.strip_suffix(end));
    match style(key) {
        Some(_) => format!("`{}`", name.trim_start_matches('_').replace('_', "-")),
        None if key.starts_with("command.") => format!("`{}`", overload.unwrap_or(name)),
        None => format!("`{name}`{kind}"),
    }
}

impl DevState {
    /// The text, then each file and line.
    fn with_places(&self, mut text: String, at: impl Iterator<Item = (String, usize)>) -> String {
        let places: BTreeSet<_> = at
            .map(|(file, line)| (self.display_file(Path::new(&file)), line))
            .collect();
        for (i, (file, line)) in places.iter().enumerate() {
            text += if i == 0 { " (" } else { ", " };
            text += &format!("{file}:{line}");
        }
        if !places.is_empty() {
            text.push(')');
        }
        text
    }
}

/// `hidden`, `scroll` and `auto`. The content of a `clip` box still sets its least size.
const SCROLLERS: [u16; 3] = [1, 2, 3];

/// `align-self: baseline`.
const SELF_BASELINE: u16 = 8;

/// Styles that can make the size of a box depend on what is in it or beside it.
const RESIZES: [StyleId; 9] = [
    StyleId::PositionType,
    StyleId::MinWidth,
    StyleId::MinHeight,
    StyleId::MaxWidth,
    StyleId::MaxHeight,
    StyleId::FlexGrow,
    StyleId::FlexShrink,
    StyleId::FlexBasis,
    StyleId::AlignSelf,
];

impl Compiled {
    /// Each construct that `links` do not support, with the declarations that use it.
    fn unsupported(&self, links: Links, host: &str) -> Vec<(String, BTreeSet<u32>, String)> {
        let mut sites = BTreeMap::<String, BTreeSet<AdmissionSite>>::new();
        let mut missing = links
            .admit_with_sites(&self.plan, |site, key| {
                sites.entry(key.into()).or_default().insert(site);
            })
            .unwrap_or_default()
            .missing;
        // A call of a package has a key for the operation, its sends and its completions.
        let mut calls = BTreeMap::<StrId, BTreeSet<AdmissionSite>>::new();
        missing.retain(|key, _| {
            let named = sites.get(key).into_iter().flatten();
            let named = named.filter_map(|&site| Some((self.package_call(site)?, site)));
            let named = Vec::from_iter(named);
            for &(source, site) in &named {
                calls.entry(source).or_default().insert(site);
            }
            named.is_empty()
        });
        let calls = calls.into_iter().map(|(source, sites)| {
            let row = self
                .plan
                .modules
                .iter()
                .find(|row| self.plan.sources[row.source.0 as usize].name == source);
            let row = row.expect("a call of a package");
            let [name, package] = [row.declared, row.package].map(|id| self.plan.str(id));
            let ranges = self.map.admission_ranges(&self.plan, &sites);
            let places = ranges.into_iter().map(|at| (at.file, at.line));
            let call = format!("the call to `{name}` from `{package}`");
            let text = self.dev.with_places(call, places);
            (CALLS.to_owned(), BTreeSet::new(), text)
        });
        let named = missing.into_keys().flat_map(|key| {
            // The key of a computed style does not name the style, so its bindings do.
            let mut styles = BTreeMap::<String, BTreeSet<AdmissionSite>>::new();
            for site in sites.remove(&key).unwrap_or_default() {
                let name = self.computed_style(&key, site).unwrap_or(key.clone());
                styles.entry(name).or_default().insert(site);
            }
            if styles.is_empty() {
                styles.insert(key.clone(), BTreeSet::new());
            }
            styles
                .into_iter()
                .map(move |(name, sites)| (key.clone(), name, sites))
        });
        let named = named.map(|(key, name, sites)| {
            let mut ranges = self.map.admission_ranges(&self.plan, &sites);
            if ranges.is_empty() {
                ranges = self.map.admission_key_ranges(&self.plan, host, &key);
            }
            let places = ranges.into_iter().map(|at| (at.file, at.line));
            let text = self.dev.with_places(written(&name), places);
            let nodes = self.declarations(&key, &sites);
            (key, nodes, text)
        });
        calls.chain(named).collect()
    }

    /// The source that a package operation answers, if `site` calls one.
    fn package_call(&self, site: AdmissionSite) -> Option<StrId> {
        let source = match site {
            AdmissionSite::ModuleSource(name) | AdmissionSite::Send(name) => name,
            AdmissionSite::Resource(id) => self.plan.resources.get(id.0 as usize)?.source,
            _ => return None,
        };
        let source_of = |row: &ModulesRow| self.plan.sources[row.source.0 as usize].name;
        let mut modules = self.plan.modules.iter();
        modules
            .any(|row| source_of(row) == source)
            .then_some(source)
    }

    fn computed_style(&self, key: &str, site: AdmissionSite) -> Option<String> {
        let (AdmissionSite::Binding(id) | AdmissionSite::NodeBinding(_, id)) = site else {
            return None;
        };
        let row = self.plan.binding(id);
        let mut styles = StyleId::ALL
            .into_iter()
            .filter(|style| row.is_style(*style));
        key.ends_with("style-binding.computed")
            .then(|| styles.next())?
            .map(|style| format!("style.{}", style.name()))
    }

    fn declarations(&self, key: &str, sites: &BTreeSet<AdmissionSite>) -> BTreeSet<u32> {
        let style = style(key);
        let uses = |(index, node): (usize, exact_plan::NodesRow)| {
            let id = exact_plan::NodesId(index as u32);
            let used = sites.contains(&AdmissionSite::Node(id))
                || node.bindings.iter().any(|b| {
                    sites.contains(&AdmissionSite::Binding(b))
                        || sites.contains(&AdmissionSite::NodeBinding(id, b))
                        || style.is_some_and(|style| self.plan.binding(b).is_style(style))
                });
            used.then_some(id.0)
        };
        self.plan
            .nodes
            .iter()
            .enumerate()
            .filter_map(uses)
            .collect()
    }

    /// What can move a box and has no effect in a test that `links` alone would refuse.
    pub(super) fn unlaid(&self, links: Links, host: &str) -> Rc<[Unlaid]> {
        self.unsupported(links, host)
            .into_iter()
            .filter(|(key, ..)| exact_core_plan::authored::places_boxes(key))
            .map(|(_, nodes, text)| Unlaid { nodes, text })
            .collect()
    }

    /// The commands that `links` refuse, if they refuse nothing else.
    pub(super) fn refused_commands(&self, links: Links, host: &str) -> Option<String> {
        let named = self.unsupported(links, host);
        let commands = named.iter().all(|(key, ..)| key.starts_with("command."));
        let texts = Vec::from_iter(named.iter().map(|(.., text)| text.as_str()));
        (commands && !named.is_empty()).then(|| texts.join(", "))
    }

    /// Why an opened session has no engine for the app. `reason` stands where admission did
    /// not refuse the plan.
    pub(super) fn session_refusal(&self, links: Links, reason: String) -> String {
        let named = self.unsupported(links, "web");
        if named.is_empty() {
            return reason;
        }
        format!("The app cannot run without a host. A session cannot run {} Open it in a browser with `exact open web /`.", sentence(&named))
    }

    /// Both models refused the app. Say why for each, because an author can satisfy either.
    pub(super) fn refusal(&self, models: [(&str, Links, String); 2]) -> String {
        let mut admitted = true;
        let [web, ios] = models.map(|(host, links, reason)| {
            let named = self.unsupported(links, host);
            if named.is_empty() {
                return reason;
            }
            admitted = false;
            format!("A test cannot run {}", sentence(&named))
        });
        // A launch that fails after admission fails for the app's own reason.
        if admitted && web == ios {
            return web;
        }
        format!("The app cannot run without a host.\nWith the web's rules: {web}\nWith iOS's rules: {ios}\nTest it in a browser with `exact test web`.")
    }
}

/// The constructs, then how to write each list that no model mounts.
fn sentence(named: &[(String, BTreeSet<u32>, String)]) -> String {
    let texts = Vec::from_iter(named.iter().map(|(.., text)| text.as_str()));
    let mut said = texts.join(", ") + ".";
    for (key, ..) in named {
        if let Some(repair) = exact_core_plan::lists::repair_for(key) {
            said += &format!(" {repair}.");
        }
    }
    said
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// Why an authored test cannot measure `node`, when a construct that it ignores, or a
    /// style with a value that it cannot read, can move the box.
    pub fn unmeasured(&self, node: u32) -> Option<String> {
        self.unmeasured_place(node, false)
    }

    /// The same for a place in the node. With `inside`, the content of the node counts too.
    pub(super) fn unmeasured_place(&self, node: u32, inside: bool) -> Option<String> {
        let dev = self.inspect.dev.as_ref().filter(|dev| dev.authored)?;
        let session = self.session.as_ref()?;
        let (core, reader) = (session.core(), session.reader());
        let measured = reader.resolve(node)?;
        let mut above = BTreeSet::new();
        reader.ancestor(measured, |slot| {
            above.insert(slot);
            false
        });
        // A box whose size its content cannot change keeps the effect inside.
        let bounds = |slot: SlotId| {
            let fixed = core.computed_style(slot).is_some_and(|style| {
                let sides = [style.width, style.height];
                sides
                    .iter()
                    .all(|side| matches!(side, StyleValue::Length(_)))
                    && style.overflow.iter().all(|axis| SCROLLERS.contains(axis))
            });
            fixed
                && self.view.sites.site(core, slot).is_some_and(|(_, site)| {
                    let node = self.plan().nodes.get(site.declaration as usize);
                    node.is_some_and(|node| {
                        let mut styles = node.bindings.iter().map(|b| self.plan().binding(b));
                        !styles.any(|b| RESIZES.iter().any(|&style| b.is_style(style)))
                    })
                })
                // The text inside a box can set the baseline that places what is beside it.
                && reader
                    .ancestor(slot, |slot| {
                        core.computed_style(slot).is_some_and(|style| {
                            style.align == Align::Baseline || style.align_self == SELF_BASELINE
                        })
                    })
                    .is_none()
        };
        let reaches = |id: SlotId| {
            let parent = reader.get(id).and_then(|row| row.layout?.parent);
            let edge = parent.and_then(|parent| reader.ancestor(parent, bounds));
            edge.is_none_or(|edge| (inside || edge != measured) && above.contains(&edge))
        };
        let rows = reader.preorder(&self.view.sites.roots).flatten();
        let mounted: Vec<_> = rows
            .filter_map(|(row, _)| {
                let (_, site) = self.view.sites.site(core, row.id)?;
                Some((row.id, site.declaration))
            })
            .collect();
        let found = dev.unlaid.iter().find(|unlaid| {
            unlaid.nodes.is_empty()
                || mounted
                    .iter()
                    .any(|(id, declared)| unlaid.nodes.contains(declared) && reaches(*id))
        });
        if let Some(found) = found {
            return Some(format!(
                "{} can change this layout, and only a host applies it",
                found.text
            ));
        }
        let (style, declared) = mounted.iter().find_map(|&(id, declared)| {
            let row = reader.get(id)?;
            let style = exact_core_plan::authored::unread(&row).find(|s| s.affects_layout())?;
            reaches(id).then_some((style, declared))
        })?;
        let node = exact_plan::NodesId(declared);
        let bindings = self.plan().nodes.get(declared as usize)?.bindings;
        let sites = bindings
            .iter()
            .filter(|&b| self.plan().binding(b).is_style(style))
            .map(|b| AdmissionSite::NodeBinding(node, b))
            .collect();
        let map = dev.map.as_ref()?;
        let ranges = map.admission_ranges(self.plan(), &sites).into_iter();
        let places = ranges.map(|at| (at.file, at.line));
        let text = dev.with_places(written(&format!("style.{}", style.name())), places);
        Some(format!(
            "{text} can change this layout, and the core cannot read its value"
        ))
    }
}
