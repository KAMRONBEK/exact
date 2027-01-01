//! The books that a product can link, and the one constructor that lowers a plan into them.
use super::*;

pub type Lower = fn(&[u8]) -> Result<Vec<Step>, String>;
pub type Run = fn(&[Step], &Plan, &mut dyn Scope) -> Result<Value, Trap>;
pub type DataLink = fn(
    &Plan,
    Lower,
    Option<FetchLink>,
    Vec<usize>,
    &[usize],
    Option<(viewport::Project, viewport::Sample)>,
    Option<terminal_surface::Project>,
    Option<host_facts::Project>,
) -> Result<Box<dyn Book>, String>;
pub const SOURCES: DataLink = lower::<true, true, false, false, 0, 0, 0>;
pub const READS: DataLink = lower::<false, false, false, false, 0, 0, 0>;
pub const HTTP_SENDS: DataLink = lower::<true, false, false, false, 0, 0, 0>;

/// The book of a host that opens any plan. A second one for plans without failure handlers would
/// save 32 bytes a mutation and link the whole book again.
pub const DYNAMIC: DataLink = lower::<true, true, true, true, 1, 1, 1>;

/// The book of a document that a server renders for a request.
#[cfg(not(exact_core_product))]
pub const DOCUMENT: DataLink =
    |plan, lower, fetch, failures, joins, viewport, terminal, host_facts| {
        let link = DYNAMIC;
        let mut book = link(
            plan, lower, fetch, failures, joins, viewport, terminal, host_facts,
        )?;
        book.release_any_number();
        Ok(book)
    };

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Members {
    None,
    Http,
    Calls,
}

pub const fn data_link<const P: bool, const F: usize>(
    sends: bool,
    calls: bool,
    members: Members,
) -> DataLink {
    selected_link::<P, F, 0>(sends, calls, members)
}

pub const fn selected_link<const P: bool, const F: usize, const OWNERS: usize>(
    sends: bool,
    calls: bool,
    members: Members,
) -> DataLink {
    const fn select<const S: bool, const C: bool, const P: bool, const F: usize, const O: usize>(
        members: Members,
    ) -> DataLink {
        match members {
            Members::None => lower::<S, C, false, P, F, 0, O>,
            Members::Http => lower::<S, C, true, P, F, 0, O>,
            Members::Calls => lower::<S, C, true, P, F, 1, O>,
        }
    }
    match (sends, calls) {
        (false, _) => select::<false, false, P, F, OWNERS>(members),
        (true, false) => select::<true, false, P, F, OWNERS>(members),
        (true, true) => select::<true, true, P, F, OWNERS>(members),
    }
}

struct Resources {
    rows: Vec<Resource>,
    viewport: Option<Box<Samples<viewport::Sample, viewport::Project>>>,
    terminal_surface: Option<Box<Samples<terminal_surface::Sample, terminal_surface::Project>>>,
    host_facts: Option<Box<Samples<host_facts::HostFacts, host_facts::Project>>>,
    polls: Option<Box<polls::Samples>>,
    #[cfg(exact_live_reads)]
    feeds: feeds::Feeds,
    fetch_by_source: FastMap<u32, usize>,
}

// Only these three choices affect reads. Share their constructor across
// the book variants that differ in writes, failure handlers or ownership.
#[inline(never)]
fn resources<const CALLS: bool, const MEMBERS: bool, const PAGINATED: bool>(
    plan: &Plan,
    lower: Lower,
    fetch: Option<FetchLink>,
    dependent_joins: &[usize],
    viewport: Option<(viewport::Project, viewport::Sample)>,
    terminal_surface: Option<terminal_surface::Project>,
    host_facts: Option<host_facts::Project>,
) -> Result<Resources, String> {
    if !PAGINATED && !plan.resource_pages.is_empty() {
        return Err("link paginated resources".into());
    }
    let mut page_count = 0;
    let fetch_by_source: FastMap<u32, usize> = plan
        .fetches
        .iter()
        .enumerate()
        .map(|(index, row)| (plan.sources[row.source.0 as usize].name.0, index))
        .collect();
    let source_by_name: FastMap<u32, usize> = plan
        .sources
        .iter()
        .enumerate()
        .rev()
        .map(|(i, s)| (s.name.0, i))
        .collect();
    // A local stream can have an argument named "poll".
    let stream = |m: &exact_plan::ModulesRow| CALLS && plan.str(m.package).starts_with("local/");
    let live_by_source: FastMap<u32, usize> = plan
        .modules
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, m)| {
            m.live && !m.send && (stream(m) || plan.str(m.substitute).contains("\"poll\""))
        })
        .map(|(i, m)| (plan.sources[m.source.0 as usize].name.0, i))
        .collect();
    let mut page_views = (PAGINATED && !plan.resource_pages.is_empty())
        .then(|| pages::projection::group_views(plan))
        .unwrap_or_default();
    let (mut fit_cache, mut fit_stack) = (vec![None; plan.types.len()], Vec::new());
    let mut zero_cache: Vec<Option<Value>> = vec![None; plan.types.len()];
    let (mut samples, mut term_samples, mut host_samples, mut poll_samples) =
        (None, None, None, None);
    let mut resources = Vec::with_capacity(plan.resources.len());
    for (index, row) in plan.resources.iter().enumerate() {
        let (name, source) = (plan.str(row.name), plan.str(row.source));
        let signature = source_by_name
            .get(&row.source.0)
            .map(|&i| &plan.sources[i])
            .ok_or_else(|| format!("declare the source signature for {source}"))?;
        // A reply settles the resource's own type, which the plan must declare alike.
        let each = MEMBERS.then(|| plan.resource_each(row)).flatten();
        if !MEMBERS && row.each.len != 0 {
            return Err("link resource members".into());
        }
        let pages = PAGINATED
            .then(|| plan.pagination(exact_plan::ResourcesId(index as u32)))
            .flatten();
        let ty = if each.is_some() || pages.is_some() {
            plan.type_(row.ty).elem.ok_or("declare a member list")?
        } else {
            row.ty
        };
        let sampled_viewport = source == "exactViewport";
        let sampled_surface = source == "exactSurface" && terminal_surface.is_some();
        let sampled_host = !sampled_surface
            && host_facts.is_some_and(|project| host_facts::samples(plan, row, project));
        let live = (!sampled_viewport && !sampled_surface && !sampled_host)
            .then(|| live_by_source.get(&row.source.0).map(|&i| &plan.modules[i]))
            .flatten();
        let streamed = live.is_some_and(stream);
        let sampled = matches!(source, "exactGeometry" | "exactNativeChain")
            || sampled_viewport
            || sampled_surface
            || sampled_host
            || live.is_some() && !streamed;
        if sampled && pages.is_some() {
            return Err(format!("declare {name} over a request source"));
        }
        let sample = if sampled_viewport {
            let (project, sample) = viewport.ok_or("link viewport sampling")?;
            if row.args.len != 0 || each.is_some() || project(plan, ty, &sample).is_none() {
                return Err(format!("declare the viewport fields observed by {name}"));
            }
            Samples::register(&mut samples, index, sample, project);
            SampleKind::Viewport
        } else if sampled_surface {
            let project = terminal_surface.ok_or("link terminal surface sampling")?;
            let sample = terminal_surface::Sample::default();
            if row.args.len != 1 || each.is_some() || project(plan, ty, &sample).is_none() {
                return Err(format!(
                    "declare the terminal surface fields observed by {name}"
                ));
            }
            Samples::register(&mut term_samples, index, sample, project);
            SampleKind::TerminalSurface
        } else if sampled_host {
            let project = host_facts.ok_or("link host facts sampling")?;
            let facts = host_facts::HostFacts::default();
            if each.is_some() || project(plan, row, &facts).is_none() {
                return Err(format!("declare the host fact fields observed by {name}"));
            }
            Samples::register(&mut host_samples, index, facts, project);
            // A change to another fact does not bring the app new counts.
            let frames = host_facts::LINKS_FRAMES && source == exact_plan::FRAMES;
            if let (true, Some(samples)) = (frames, &mut host_samples) {
                samples.rows.pop();
            }
            SampleKind::HostFact
        } else if streamed {
            if each.is_some() || pages.is_some() {
                return Err(format!(
                    "declare {name} over a stream without `pages` or `for`"
                ));
            }
            SampleKind::Stream(Default::default())
        } else if let Some(module) = live {
            if each.is_some() {
                return Err(format!("declare a scalar polled resource for {name}"));
            }
            let entry = polls::from_module(plan, index, ty, plan.str(module.substitute))
                .ok_or_else(|| format!("declare a polled live substitute for {name}"))?;
            let entries = &mut poll_samples
                .get_or_insert_with(|| Box::new(polls::Samples::default()))
                .entries;
            entries.push(entry);
            SampleKind::Poll(entries.len() - 1)
        } else if source == "exactAccount" {
            SampleKind::Account
        } else {
            SampleKind::None
        };
        // Geometry admission checks each reader's optional threshold. The shared
        // source signature records only the first reader's arguments.
        let arity_matches = signature.params.len == row.args.len
            || source == "exactGeometry"
                && matches!((signature.params.len, row.args.len), (1, 2) | (2, 1));
        if !arity_matches || (!sampled && !answers(plan, signature.ty, ty)) {
            return Err(format!("declare {name} with its source's signature"));
        }
        if !stand_in_fits_cached(plan, ty, &mut fit_cache, &mut fit_stack) {
            return Err(format!("bound the depth and size of {name}'s type"));
        }
        let mut placeholder = |ty: TypesId| {
            if row.placeholder_value.len != 0 {
                Value::from_bytes(plan.bytes(row.placeholder_value))
                    .ok()
                    .filter(|v| v.conforms(plan, ty))
            } else {
                let slot = &mut zero_cache[ty.0 as usize];
                if slot.is_none() {
                    *slot = zero(plan, ty).filter(|v| v.conforms(plan, ty));
                }
                slot.clone()
            }
            .ok_or_else(|| format!("declare a stand-in of the resource's type for {name}"))
        };
        let baked = (!sampled && row.initial.len != 0 && row.initial_args.len != 0)
            .then(|| match Value::from_bytes(plan.bytes(row.initial_args)) {
                Ok(Value::List(items)) if items.len() == row.args.len as usize => Some(Baked {
                    args: items,
                    bytes: row.initial,
                    ready: Default::default(),
                }),
                _ => None,
            })
            .flatten();
        let body = |i| lower(&plan.code_at(plan.arg(i).expr)).map(Vec::into_boxed_slice);
        resources.push(Resource {
            name: name.into(),
            source: source.into(),
            ty,
            context: row.context as usize,
            placeholder: if each.is_some() {
                Value::list(Vec::new())
            } else {
                plan.page_default(row, placeholder(row.ty)?, false)
            },
            baked,
            args: row
                .args
                .iter()
                .map(body)
                .collect::<Result<Vec<_>, _>>()?
                .into_boxed_slice(),
            gate: row.gate.iter().next().map(body).transpose()?,
            mount: row.gate.iter().nth(1).map(body).transpose()?,
            held: Asked::default(),
            family: if let Some(pages) = pages {
                let views = page_views.remove(&index).unwrap_or_default();
                let state = pages::Pages::new(plan, pages, lower, page_count, views)?;
                page_count += 1;
                Some(Box::new(state))
            } else {
                each.map(|(list, key)| {
                    Ok::<Box<dyn core::any::Any>, String>(Box::new(members::Family {
                        dependent_join: dependent_joins.binary_search(&index).is_ok(),
                        visit_inputs: plan
                            .visit_inputs
                            .binary_search_by_key(&(index as u32), |v| v.resource.0)
                            .is_ok(),
                        list: lower(&plan.code_at(list))?,
                        key: lower(&plan.code_at(key))?,
                        initial: placeholder(ty)?,
                        live: Default::default(),
                    }))
                })
                .transpose()?
            },
            binding: 0,
            #[cfg(not(exact_core_product))]
            any_number: false,
            sample: sample.into(),
            fetch: fetch_by_source
                .get(&row.source.0)
                .map(|&i| {
                    fetch
                        .map(|l| (plan.fetches[i].clone(), l))
                        .ok_or("link the declared HTTP sources")
                })
                .transpose()?,
        });
    }
    #[cfg(exact_live_reads)]
    let mut feeds = feeds::Feeds::default();
    #[cfg(exact_live_reads)]
    for (index, row) in plan.resources.iter().enumerate() {
        let source = source_by_name[&row.source.0] as u32;
        if plan.is_live(exact_plan::SourcesId(source)) && row.each.len == 0 {
            feeds.register(index);
        }
    }
    Ok(Resources {
        rows: resources,
        viewport: samples,
        terminal_surface: term_samples,
        host_facts: host_samples,
        polls: poll_samples,
        #[cfg(exact_live_reads)]
        feeds,
        fetch_by_source,
    })
}

#[inline(never)]
fn lower<
    const SENDS: bool,
    const CALLS: bool,
    const MEMBERS: bool,
    const PAGINATED: bool,
    const F: usize,
    const W: usize,
    const OWNERS: usize,
>(
    plan: &Plan,
    lower: Lower,
    fetch: Option<FetchLink>,
    failure_readers: Vec<usize>,
    dependent_joins: &[usize],
    viewport: Option<(viewport::Project, viewport::Sample)>,
    terminal_surface: Option<terminal_surface::Project>,
    host_facts: Option<host_facts::Project>,
) -> Result<Box<dyn Book>, String> {
    let reads = resources::<CALLS, MEMBERS, PAGINATED>(
        plan,
        lower,
        fetch,
        dependent_joins,
        viewport,
        terminal_surface,
        host_facts,
    )?;
    let sends = if SENDS { &plan.mutations[..] } else { &[] };
    Ok(Box::new(Data::<
        SENDS,
        CALLS,
        MEMBERS,
        PAGINATED,
        F,
        W,
        OWNERS,
    > {
        observers: book::Observers::new(sends.iter().filter(|m| plan.slot(m.slot).owner.is_some())),
        viewport: reads.viewport,
        terminal_surface: reads.terminal_surface,
        host_facts: reads.host_facts,
        polls: reads.polls,
        #[cfg(exact_live_reads)]
        feeds: reads.feeds,
        #[cfg(exact_timeouts)]
        limits: Default::default(),
        resources: reads.rows,
        local_slots: plan.slots.len(),
        failure_readers,
        mutation_by_slot: sends.iter().enumerate().map(|(i, m)| (m.slot, i)).collect(),
        next: 1,
        mutations: vec![mutations::Mutation::default(); sends.len()],
        due: if SENDS
            && (F != 0 && !plan.mutation_failures.is_empty()
                || sends
                    .iter()
                    .any(|r| r.mode == exact_plan::MutationMode::Queue || r.then.is_some()))
        {
            mutations::Deadlines::new(sends.len())
        } else {
            Default::default()
        },
        refresh_writers: vec![0; plan.resources.len()],
        fetch_by_source: reads.fetch_by_source,
        fetch_link: fetch,
        ..Data::default()
    }))
}
