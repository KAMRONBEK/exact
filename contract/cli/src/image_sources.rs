//! Image sources for decoder selection and offline builds (LLP 1240.003, LLP 1224.000).

use contract_types::url::RASTER_DATA_IMAGE_PREFIXES;
use exact_core_link::loaded_input;
use exact_core_plan::{closed_string_words, BindingKey};
use exact_kernel_style::{decorations::ATOM_FACE_FIELDS, PropId};
use exact_plan::bytecode::stack::{Detail, Input, StackTypes};
use exact_plan::{ArmsId, Code, ComponentUsesRow, Opcode, Plan, Stdlib, TypeKind, TypesId};
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};

/// Whether the source of an image, the poster of a video, or the icon of an inline atom can be a
/// raster data URL.
/// A field, a list row or a reply can supply the whole URL.
pub fn uses_image_data(plan: &Plan) -> bool {
    uses_source(plan, false, starts_as_header)
}

/// Whether an image, inline icon, media item or frame could need network access.
pub fn needs_network_source(plan: &Plan) -> bool {
    uses_source(plan, true, |text, part| {
        let source = text.trim();
        if ["symbol:", "app:/", "data:", "file:", "content:"]
            .iter()
            .any(|prefix| {
                source
                    .get(..prefix.len())
                    .is_some_and(|s| s.eq_ignore_ascii_case(prefix))
            })
        {
            return false;
        }
        part == Part::Start || source.starts_with("//") || source.contains(':')
    })
}

fn uses_source(plan: &Plan, include_media: bool, matches: fn(&str, Part) -> bool) -> bool {
    plan.bindings.iter().enumerate().any(|(index, b)| {
        let arm = || {
            let holds = |n: &exact_plan::NodesRow| n.bindings.iter().any(|b| b.0 as usize == index);
            plan.nodes.iter().find(holds).and_then(|n| n.arm)
        };
        source_matches(plan, b, arm, include_media, &|_| true, matches)
    })
}

/// Visit each complete name or literal prefix in an image binding, including
/// the icons of inline atoms. An unknown source has the empty prefix.
/// `calls` selects the component calls whose arguments can supply the source.
pub fn visit_image_source(
    plan: &Plan,
    binding: exact_plan::BindingsRow,
    arm: Option<ArmsId>,
    calls: &dyn Fn(&ComponentUsesRow) -> bool,
    mut visit: impl FnMut(&str, bool),
) {
    let unknown = source_matches(
        plan,
        binding,
        || arm,
        false,
        calls,
        |text, part| {
            visit(text, part == Part::Start);
            false
        },
    );
    if unknown {
        visit("", true);
    }
}

fn source_matches(
    plan: &Plan,
    b: exact_plan::BindingsRow,
    arm: impl FnOnce() -> Option<ArmsId>,
    include_media: bool,
    calls: &dyn Fn(&ComponentUsesRow) -> bool,
    mut matches: impl FnMut(&str, Part) -> bool,
) -> bool {
    let faces = b.is_prop(PropId::AtomFaces);
    let image = [
        PropId::ImageSource,
        PropId::Poster,
        PropId::ImagePlaceholder,
    ]
    .iter()
    .any(|&prop| b.is_prop(prop));
    let media = include_media && (b.is_prop(PropId::Src) || b.is_prop(PropId::MediaArtwork));
    if !(faces || image || media) {
        return false;
    }
    let mut found = false;
    if !faces && closed_string_words(plan, &b, |s| found |= matches(s, Part::Source)) {
        return found;
    }
    let part = if faces { Part::Faces } else { Part::Source };
    Sources {
        plan,
        calls,
        matches: &mut matches,
        seen: BTreeSet::new(),
    }
    .can_match(b.expr, arm(), part)
}

/// A host skips the spaces before a URL and ignores the case of its header.
fn starts_as_header(text: &str, part: Part) -> bool {
    let text = text.trim_start_matches(' ').as_bytes();
    RASTER_DATA_IMAGE_PREFIXES.iter().any(|header| {
        let n = header.len().min(text.len());
        (n == header.len() || part == Part::Start)
            && text[..n].eq_ignore_ascii_case(&header.as_bytes()[..n])
    })
}

/// The place of the icon among the fields of an `AtomFace`. Any other type has none.
fn face_icon(plan: &Plan, ty: TypesId) -> Option<usize> {
    let fields = plan.type_(ty).fields.iter();
    let face = fields
        .map(|f| plan.str(plan.field(f).name))
        .eq(ATOM_FACE_FIELDS);
    ATOM_FACE_FIELDS
        .iter()
        .position(|name| face && *name == "icon")
}

/// A value of this type is an `AtomFace`, or a list or an option of them.
fn holds_faces(plan: &Plan, ty: TypesId) -> bool {
    std::iter::successors(Some(ty), |ty| plan.type_(*ty).elem)
        .any(|ty| face_icon(plan, ty).is_some())
}

/// What an expression supplies.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Part {
    /// A list of `AtomFace` records, whose icons are sources.
    Faces,
    Source,
    /// The start of a source, to which something is appended.
    Start,
}

/// How a computed text starts.
enum Start {
    With(Detail),
    Derive(u32),
    /// A number or a boolean.
    Never,
}

/// Follows a source to the start of each text that it can be. Only the start can rule out a data
/// URL: `assets/${id}.png` never is one, and `${folder}/a.png` can be.
struct Sources<'a> {
    plan: &'a Plan,
    calls: &'a dyn Fn(&ComponentUsesRow) -> bool,
    matches: &'a mut dyn FnMut(&str, Part) -> bool,
    seen: BTreeSet<(u32, u32, Option<ArmsId>, Part)>,
}

impl Sources<'_> {
    fn can_match(&mut self, code: Code, arm: Option<ArmsId>, part: Part) -> bool {
        if !self.seen.insert((code.offset, code.len, arm, part)) {
            return false;
        }
        let (plan, faces) = (self.plan, part == Part::Faces);
        let mut types = StackTypes::<0>::default();
        let (mut starts, mut texts, mut lists) = (BTreeMap::new(), Vec::new(), Vec::new());
        // The expression reads faces that something else built.
        let open = Cell::new(false);
        let value = types.trace(
            plan,
            &plan.code_at(code),
            |step| {
                let input = loaded_input(plan, arm, step);
                if let (true, Some(Input::Declared(ty))) = (faces, &input) {
                    if holds_faces(plan, *ty) {
                        match step.op {
                            Opcode::LoadDerive => lists.push(step.args[0] as u32),
                            _ => open.set(true),
                        }
                    }
                }
                input
            },
            |step, stack| {
                let id = step.args[0] as u32;
                let start = match (step.op, stack) {
                    (Opcode::Concat, [.., (_, left), _]) => Start::With(*left),
                    (Opcode::Call, [.., (TypeKind::Number | TypeKind::Bool, _)])
                        if Stdlib::from_wire(id as u8) == Some(Stdlib::ToString) =>
                    {
                        Start::Never
                    }
                    (Opcode::LoadDerive, _) => Start::Derive(id),
                    (Opcode::Record, stack) if faces => {
                        let after = |icon| ATOM_FACE_FIELDS.len() - 1 - icon;
                        let icon = face_icon(plan, TypesId(id))
                            .and_then(|icon| stack.iter().rev().nth(after(icon)));
                        return texts.extend(icon.map(|(_, icon)| (*icon, Part::Source)));
                    }
                    (Opcode::Field, [.., (_, Detail::Typed(ty))]) if faces => {
                        let field = plan.type_(*ty).fields.iter().nth(id as usize);
                        let read = field.is_some_and(|f| holds_faces(plan, plan.field(f).ty));
                        return open.set(open.get() || read);
                    }
                    _ => return,
                };
                starts.insert(step.pc, start);
            },
        );
        let Some((_, value)) = value.filter(|_| !open.get()) else {
            return true;
        };
        if !faces {
            texts.push((value, part));
        }
        if (lists.into_iter()).any(|id| self.derive_can_match(id, Part::Faces)) {
            return true;
        }
        while let Some((text, part)) = texts.pop() {
            let start = match text {
                Detail::Choice(i) => {
                    let (a, b) = types.choice(i);
                    texts.extend([(a, part), (b, part)]);
                    continue;
                }
                Detail::Literal(id) if (self.matches)(plan.str(id), part) => return true,
                Detail::Literal(_) => continue,
                Detail::Source(pc) => starts.get(&pc),
                _ => None,
            };
            match start {
                Some(Start::With(left)) => texts.push((*left, Part::Start)),
                Some(Start::Never) => {}
                Some(Start::Derive(id)) if !self.derive_can_match(*id, part) => {}
                _ => return true,
            }
        }
        false
    }

    fn derive_can_match(&mut self, id: u32, part: Part) -> bool {
        let plan = self.plan;
        let Some((def, prop)) = plan.component_prop(id) else {
            let row = plan.derives.get(id as usize);
            return row.is_none_or(|row| self.can_match(row.body, row.owner, part));
        };
        // A component's prop takes its value from each selected use of the component.
        let calls = self.calls;
        let mut uses = (plan.component_uses.iter()).filter(|u| u.def == def && calls(u));
        uses.any(|u| {
            let arg = u.args.iter().nth(prop as usize);
            arg.is_none_or(|arg| self.can_match(plan.arg(arg).expr, u.arm, part))
        })
    }
}
