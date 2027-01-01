//! The rows, features, commands and opcodes of a plan, each counted under its name.
use super::*;
use alloc::collections::{BTreeMap, BTreeSet};
use exact_core::vm::KeyTable;
use exact_plan::{bytecode::Instruction, Code, CodeSlice, StrId};
use AdmissionHost::{AndroidCanvas, AppKit, Gtk};

pub(super) struct Counts {
    pub(super) bodies: KeyTable<usize>,
    #[cfg(not(any(exact_core_no_std, exact_core_product)))]
    pub(super) modals: BTreeSet<StrId>,
}

/// Whether the census reads more of an instruction than its operation.
fn counts_operands(op: Opcode) -> bool {
    use Opcode::{Call, Command, Send, StoreSlot};
    matches!(op, Call | Command | StoreSlot | Send)
}

/// Count references to each body and collect possible literal modal targets.
/// With `pooled`, `code_at` borrows from one block.
pub(super) fn count<'a, const DATA: bool, const SELECT: u32>(
    p: &Plan,
    links: Links,
    host: AdmissionHost,
    scan: &mut code::Scan,
    (pooled, code_at): (bool, &impl Fn(Code) -> CodeSlice<'a>),
    site: &mut impl FnMut(AdmissionSite, &str),
    record: &mut impl FnMut(&str, usize),
) -> Counts {
    let preview = links.preview(host);
    #[cfg(not(any(exact_core_no_std, exact_core_product)))]
    let silent = links.silent_sequence();
    #[cfg(not(any(exact_core_no_std, exact_core_product)))]
    if links.native.is_some_and(|t| t.sequence_observer)
        && (p.sequences.len() > 1
            || p.sequences.iter().any(|row| {
                row.keyed
                    || row.ended.is_some()
                    || !silent
                        && [row.clock, row.clock_out]
                            .iter()
                            .any(|code| native_tables::literal_string(p, *code) != Some(""))
            }))
    {
        record("sequence.unsupported", 1);
    }
    let controls = || SELECT & links.property_mask & CONTROLS != 0;
    let uikit = native_tables::uikit_scene(host, links.style_column);
    let apple = uikit || host == AppKit;
    let sources = DATA.then(|| Sources::new(p));
    if (!DATA || links.data.is_none()) && needs_data(p) {
        record("resources.unlinked", 1);
    }
    let mutation_slots: BTreeSet<_> = if DATA {
        resources::inspect::<SELECT>(p, &links, host, site, record);
        exact_core::small_set(p.mutations.iter().map(|m| m.slot))
    } else {
        Default::default()
    };
    for (key, n) in p.section_counts() {
        if theme::skips_table(links, key) {
            continue;
        }
        record(key, n);
    }
    // A theme entry can change every node. Check even the rows no literal names.
    if let (false, Some(theme)) = (p.theme.is_empty(), links.theme) {
        if !theme.contextual {
            let scale = host.uikit_viewport(links.style_column);
            let contextual = |r: &exact_plan::ThemeRow| {
                #[cfg(exact_theme_modes)]
                if crate::modes::follows(p, r) {
                    return false;
                }
                let name = p.str(r.name);
                r.slices.len != 0
                    || (theme.colour)(p, name).is_none()
                        && (!p.str(r.role).is_empty()
                            || theme::family(p, name).is_none()
                                && theme::fixed_style(p, r, scale).is_none())
            };
            let axes = !cfg!(exact_theme_modes) && !p.axes.is_empty();
            if axes || p.theme.iter().any(contextual) {
                record("theme.contextual", 1);
            }
        }
    } else if !p.theme.is_empty() {
        record("theme.unlinked", 1);
    }
    let skip_seq = |k: &str| theme::contextual(links) && k.starts_with("sequences.");
    catalog::header(p, &mut |k| record(k, usize::from(!skip_seq(k))));
    catalog::features(p, &mut |pr, v| {
        if !skip_seq(pr) {
            record(&catalog::qualified(pr, v), 1);
        }
    });
    let writer = links.property_mask & CLIPBOARD_WRITER != 0;
    let mut required = None;
    let mut export = None;
    let mut admits_clipboard = |site| {
        (preview
            || host.supports_clipboard()
            || host == AdmissionHost::Portable && links.windows_display())
            && links
                .clipboard
                .is_some_and(|check| check(p, site, writer, &mut required))
    };
    for row in &p.modules {
        if !row.live && p.str(row.package).starts_with("local/") {
            continue;
        }
        catalog::module_features(p, row, &mut |prefix, value| {
            if prefix == "modules.send" && admits_clipboard(ClipboardSite::Module(row)) {
                return;
            }
            let key = catalog::qualified(prefix, value);
            let source = p.sources[row.source.0 as usize].name;
            site(AdmissionSite::ModuleSource(source), &key);
            record(&key, 1);
        });
    }
    let commands = SELECT & HOST_COMMANDS != 0;
    let one_way_url = commands && url_opener(host, apple, preview);
    #[cfg(feature = "web-links")]
    let one_way_url = one_way_url
        || matches!(host, AdmissionHost::Portable | Gtk)
            && links.native.is_some_and(|tables| tables.web_links);
    // Products check even scalar bodies against the evaluator they link.
    // Charge every reference when a body is shared.
    let keep_codes = links.product.is_some() && links.body.admits.is_some();
    let mut opcodes = [0; Opcode::WIRE_COUNT];
    let mut calls = [0; Stdlib::ALL.len()];
    let mut code_counts = KeyTable::<usize>::new();
    p.each_step_body(&mut |body| {
        if !keep_codes && pooled {
            let bytes = code_at(body);
            if code::Scan::scalar(&bytes).is_some() {
                opcodes[bytes[0] as usize] += 1;
                opcodes[Opcode::Return as usize] += 1;
                return;
            }
        }
        code_counts.bump_pair(body.offset, body.len);
    });
    #[cfg(not(any(exact_core_no_std, exact_core_product)))]
    let mut modals = BTreeSet::new();
    // What the operands of an instruction count for. See `counts_operands`.
    let mut count_operands = |body: &[u8], i: Instruction, count: usize| {
        #[cfg(any(exact_core_no_std, exact_core_product))]
        let _ = body;
        if i.op == Opcode::Call {
            calls[i.args[0] as usize] += count;
        }
        if i.op == Opcode::Command {
            let name = p.str(StrId(i.args[0] as u32));
            #[cfg(not(any(exact_core_no_std, exact_core_product)))]
            if name == "showModal" {
                // An operand can look like a push. Only the panel walk may
                // confirm the target, and only real string IDs can match.
                if let [.., op, a, b, c, d] = body[..i.pc] {
                    let id = u32::from_le_bytes([a, b, c, d]);
                    if op == Opcode::Str as u8 && (id as usize) < p.strings.len() {
                        modals.insert(StrId(id));
                    }
                }
            }
            let copy = i.args[1] == 1
                && admits_clipboard(ClipboardSite::Command(name))
                && (apple || name != COPY_IMAGE || p.module_named(name).is_some());
            match (name, i.args[1]) {
                // An unreachable write needs no host command.
                _ if copy && (!writer || controls()) => {}
                _ if copy => record("command.copyText", count),
                ("showPopover" | "togglePopover", 3) if host.presenter() == AndroidCanvas => {
                    record(&format!("command.{name}.sourceRect"), count)
                }
                ("showPopover", 4) if host.presenter() == AndroidCanvas => {
                    record("command.showPopover.selectionStart", count)
                }
                ("setSelectionRange", 5) if matches!(host.presenter(), Gtk | AndroidCanvas) => {
                    record("command.setSelectionRange.affinity", count)
                }
                _ if controls() && name != support::ROOT_FONT_COMMAND => {}
                (name, arity) if host.is_text_export(p, name, arity) => {
                    if host.counts_text_export(p, &mut export) {
                        record("command.saveFile.text", count)
                    }
                }
                ("scrollBy", 2) => record("command.scrollBy.page", count),
                ("requestFullscreen", 0) => record("command.requestFullscreen.window", count),
                ("openURL", 2) if one_way_url => record("command.openURL.reply", count),
                ("setSelectionRange", 4) if commands && uikit => {
                    record("command.setSelectionRange.direction", count)
                }
                _ if name.starts_with(exact_plan::REVEAL_THEN) => {
                    record("command.scrollIntoView.then", count)
                }
                _ if name.starts_with(exact_plan::SELECTION_THEN) => {
                    record("command.setSelectionRange.then", count)
                }
                _ if name.starts_with(exact_plan::MOTION_THEN) => {
                    record("command.motion.then", count)
                }
                _ => record(&format!("command.{name}"), count),
            }
        }
        if DATA && i.op == Opcode::StoreSlot && mutation_slots.contains(&SlotsId(i.args[0] as u32))
        {
            record("mutations.assigned", count);
        }
        if i.op == Opcode::Send {
            let sources = sources.as_ref();
            resources::send::<DATA, SELECT>(p, links, sources, &i, count, site, record);
        }
    };
    let mut shapes = BTreeMap::<u32, Vec<(Code, usize)>>::new();
    for (offset, len, count) in code_counts.iter_pairs() {
        let code = Code { offset, len };
        if let Some(shape) = p.code_shape(code) {
            shapes.entry(shape.offset).or_default().push((code, count));
            continue;
        }
        let body = code_at(code);
        scan.walk(&body, |i| {
            opcodes[i.op as usize] += count;
            if counts_operands(i.op) {
                count_operands(&body, i, count);
            }
        });
    }
    if p.shares_code_shapes() {
        // Bodies of one shape have the same operations. Walk one of them, and read from each
        // only the instructions whose operands count.
        for bodies in shapes.values() {
            let total: usize = bodies.iter().map(|(_, count)| count).sum();
            let mut places = Vec::new();
            scan.walk(&code_at(bodies[0].0), |i| {
                opcodes[i.op as usize] += total;
                if counts_operands(i.op) {
                    places.push(i.pc);
                }
            });
            for &(code, count) in bodies {
                let body = code_at(code);
                for &pc in &places {
                    count_operands(&body, scan.at(&body, pc), count);
                }
            }
        }
    }
    for (op, n) in Opcode::ALL
        .into_iter()
        .map(|op| (op, opcodes[op as usize]))
        .filter(|&(_, n)| n != 0)
    {
        record(&format!("opcode.{op:?}"), n);
    }
    for (f, n) in Stdlib::ALL.into_iter().zip(calls).filter(|&(_, n)| n != 0) {
        record(&format!("stdlib.{}", f.name()), n);
    }
    if (p.surface == "terminal" && links.style_column != Some(StyleColumn::Terminal))
        || !matches!(p.surface.as_str(), "" | "gui" | "terminal")
    {
        record("surface.non-gui", 1);
    }
    // Custom font stacks and members (`plan.stacks`, `plan.stack_members`, `plan.families`,
    // `plan.faces`) are carried directly to hosts by stack ordinal (`LLP 1019`).
    if let (true, Some(sources)) = (DATA, sources.as_ref()) {
        resources::completions(p, sources, controls(), site, record);
    }
    Counts {
        bodies: code_counts,
        #[cfg(not(any(exact_core_no_std, exact_core_product)))]
        modals,
    }
}
