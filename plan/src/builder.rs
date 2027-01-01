//! Builds a plan row by row: string interning, code and data pools, and typed
//! row insertion returning validated ids.
//!
//! The compiler's lowering and the hand-built test plans both go through
//! this, so a plan is constructed in exactly one way and `Plan::validate`
//! is the one gate before encoding.

use crate::asm::{Asm, Expansion};
use crate::generated::*;
use crate::value::Value;
use crate::{Bytes, Code, Plan, PlanError, StrId};
use exact_sort::SmallSort;
use std::collections::HashMap;
use std::hash::{BuildHasher, BuildHasherDefault, Hasher};

mod defaults;
#[cfg(any(exact_functions, exact_count_scalars))]
mod functions;
mod routes;
mod runs;
mod sheets;
mod sources;
mod timers;
mod visit_inputs;
#[cfg(exact_time_zones)]
mod zones;

/// One face of a declared family, as [`PlanBuilder::font_family`] takes it:
/// `@font-face`'s descriptors (LLP 1019 D2).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Face<'a> {
    /// App-relative TTF/OTF source.
    pub source: &'a str,
    /// CSS weights, low and high; one weight is both.
    pub weight: [u16; 2],
    /// Widths in tenths of a percent, low and high; `[1000, 1000]` is normal.
    pub stretch: [u16; 2],
    /// Italic, rather than normal.
    pub italic: bool,
    /// The text sizes that the file has drawings for, low and high in CSS pixels; `[0, 0]` is
    /// one drawing for every size.
    pub optical: [u16; 2],
}

/// The names of the derives that carry a settled false and true ([`PlanBuilder::guard`]).
pub const GUARDS: [&str; 2] = ["#app-data-guard-false", "#app-data-guard-true"];

/// A plan under construction.
#[derive(Debug, Default)]
pub struct PlanBuilder {
    pub(crate) plan: Plan,
    interned: HashMap<String, StrId, BuildHasherDefault<BodyHasher>>,
    /// Every code body appended so far, by content: an identical body is
    /// shared. Each reference is validated on its own (`check_code`), so a
    /// shared body is indistinguishable from a copy to every reader.
    bodies: HashMap<u64, Code, BuildHasherDefault<BodyHasher>>,
    /// The design's values (`theme` rows' and slices'), interned at
    /// [`finish`](Self::finish) after bytecode strings, so a value-only edit
    /// keeps bytecode string ids stable. [`Plan::structure`] sorts the retained
    /// strings and remaps their references, including strings the app pass
    /// adds later (LLP 1121 stage 4).
    values: Vec<(ValueAt, String)>,
    /// The first of each set of equal type rows; a resumed plan can hold duplicates.
    types_by: HashMap<TypeKey, TypesId, BuildHasherDefault<BodyHasher>>,
    /// The first type row of each enum, by its members in order.
    enums_by: HashMap<Vec<StrId>, TypesId, BuildHasherDefault<BodyHasher>>,
    types_indexed: usize,
    /// Equal runs of each table share one span (see [`runs::Runs`]).
    args_by: runs::Runs,
    params_by: runs::Runs,
    writes_by: runs::Runs,
    source_params_by: runs::Runs,
    mutation_refreshes_by: runs::Runs,
    /// The functions expanded in each code body that has any.
    pub expansions: std::collections::BTreeMap<Vec<u8>, Vec<Expansion>>,
    /// Whether the plan that this one continues shares shapes. An edit undoes it.
    #[cfg(exact_code_shapes)]
    shares_shapes: bool,
}

/// A `types` row's structure: what makes two rows equal.
type TypeKey = (TypeKind, Option<TypesId>, u32, u32, StrId, u32);

fn type_key(row: &TypesRow, maximum: u32) -> TypeKey {
    (
        row.kind,
        row.elem,
        row.fields.start,
        row.fields.len,
        row.name,
        maximum,
    )
}

/// Where a design value interned at finish goes.
#[derive(Debug)]
enum ValueAt {
    Theme(usize),
    Slice(usize),
}

/// A multiply-rotate hash for the pools' dedup tables: code bodies this
/// builder assembled and the plan's own strings, so no key is adversarial
/// and SipHash's cost buys nothing.
#[derive(Default)]
struct BodyHasher(u64);

impl Hasher for BodyHasher {
    fn write(&mut self, bytes: &[u8]) {
        let mut chunks = bytes.chunks_exact(8);
        for chunk in &mut chunks {
            self.mix(u64::from_le_bytes(chunk.try_into().unwrap()));
        }
        let mut tail = [0u8; 8];
        tail[..chunks.remainder().len()].copy_from_slice(chunks.remainder());
        self.mix(u64::from_le_bytes(tail) ^ (bytes.len() as u64) << 56);
    }

    fn finish(&self) -> u64 {
        // As in CodeSlice::digest, select buckets with the high bits.
        self.0.rotate_left(16)
    }
}

impl BodyHasher {
    fn mix(&mut self, word: u64) {
        self.0 = (self.0.rotate_left(32) ^ word).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

impl Plan {
    /// Give each page chain the identity of its expressions as they now stand. Distinct reads can
    /// become one, or none, when their values are fixed.
    pub fn rekey_pages(&mut self) -> Result<(), &'static str> {
        for i in 0..self.resource_pages.len() {
            let page = &self.resource_pages[i];
            let key = crate::bytecode::page_query_key(self, page.resource, page.next_expr)?;
            let key = key.finish();
            if self.code(page.query_key_expr) != key {
                self.resource_pages[i].query_key_expr = Code {
                    offset: self.code_len() as u32,
                    len: key.len() as u32,
                };
                self.code_mut().extend(key);
            }
        }
        Ok(())
    }

    /// Append a type without interning it. A zero maximum leaves the type unbounded.
    pub fn append_type(&mut self, row: TypesRow, maximum: u32) -> TypesId {
        let index = self.types.len();
        if maximum != 0 || !self.list_maxima.is_empty() {
            self.list_maxima.resize(index, ListMaximaRow { maximum: 0 });
            self.list_maxima.push(ListMaximaRow { maximum });
        }
        self.types.push(row);
        TypesId(index as u32)
    }
}

impl PlanBuilder {
    /// Require the additional calendar labels selected at compile time.
    #[cfg(exact_date_styles)]
    pub fn date_styles(&mut self, mask: u8) {
        self.plan.date_styles.push(DateStylesRow { mask });
    }

    /// Empty, with the identities every plan must carry.
    pub fn new(kernel_schema_digest: u64, compiler_identity: u64) -> PlanBuilder {
        let mut builder = PlanBuilder {
            plan: Plan {
                kernel_schema_digest,
                compiler_identity,
                ..Plan::default()
            },
            bodies: HashMap::with_capacity_and_hasher(256, Default::default()),
            ..PlanBuilder::default()
        };
        // These eight distinct stack ids are part of the plan vocabulary.
        // A host may resolve several of them to one installed face; their
        // identities never collapse in the plan (LLP 1019 D3).
        for kind in [
            StackMemberKind::SystemUi,
            StackMemberKind::UiSansSerif,
            StackMemberKind::SansSerif,
            StackMemberKind::UiSerif,
            StackMemberKind::Serif,
            StackMemberKind::UiMonospace,
            StackMemberKind::Monospace,
            StackMemberKind::UiRounded,
        ] {
            builder.font_stack(&[(kind, None)]);
        }
        builder
    }

    /// Continue building from an existing plan (the bake rewrites resource data).
    pub fn from_plan(plan: Plan) -> PlanBuilder {
        let interned = plan
            .strings
            .iter()
            .enumerate()
            .map(|(i, s)| (s.to_owned(), StrId(i as u32)))
            .collect();
        PlanBuilder {
            #[cfg(exact_code_shapes)]
            shares_shapes: plan.shares_code_shapes(),
            plan,
            interned,
            ..PlanBuilder::default()
        }
    }

    /// Redirect code references after rewriting expressions. Page keys depend
    /// on the revised reads and must agree with them when the plan is validated.
    pub fn rewrite_code(&mut self, rewrite: &mut dyn FnMut(&mut Code)) -> Result<(), &'static str> {
        self.plan.each_code_mut(rewrite);
        self.plan.rekey_pages()
    }

    /// Intern a string.
    pub fn str(&mut self, s: &str) -> StrId {
        if let Some(id) = self.interned.get(s) {
            return *id;
        }
        let id = StrId(self.plan.strings.len() as u32);
        self.plan.strings.push(s.to_string());
        self.interned.insert(s.to_string(), id);
        id
    }

    /// Append an assembled code body, or return the identical one already
    /// in the pool.
    pub fn code(&mut self, asm: Asm) -> Code {
        self.code_if(asm, |_, _| true)
            .expect("unconditional accept")
    }

    /// Finish `asm` once and intern it into the code pool only when `accept(&bytes, &plan)` holds.
    /// Rejected bodies leave the code pool and dedup map untouched.
    pub fn code_if(
        &mut self,
        mut asm: Asm,
        accept: impl FnOnce(&[u8], &Plan) -> bool,
    ) -> Option<Code> {
        let expansions = std::mem::take(&mut asm.expansions);
        let bytes = asm.finish();
        if !accept(&bytes, &self.plan) {
            return None;
        }
        use std::collections::hash_map::Entry;
        let mut key = self.bodies.hasher().hash_one(&bytes);
        // The pool is append-only. Compare the bytes there even on a hash hit.
        let entry = loop {
            match self.bodies.entry(key) {
                Entry::Occupied(e) if self.plan.code(*e.get()) == bytes => return Some(*e.get()),
                Entry::Occupied(_) => key = key.wrapping_add(1),
                Entry::Vacant(e) => break e,
            }
        };
        let pool = self.plan.code_mut();
        let code = Code {
            offset: pool.len() as u32,
            len: bytes.len() as u32,
        };
        pool.extend_from_slice(&bytes);
        if !expansions.is_empty() {
            self.expansions.insert(bytes, expansions);
        }
        entry.insert(code);
        Some(code)
    }

    /// A one-value code body: the value's literal, then `Return`.
    pub fn constant(&mut self, v: &Value) -> Code {
        let mut asm = Asm::new();
        self.push_literal(&mut asm, v);
        self.code(asm)
    }

    fn push_literal(&mut self, asm: &mut Asm, v: &Value) {
        match v {
            Value::Number(n) => {
                asm.number(*n);
            }
            Value::Bool(b) => {
                asm.bool(*b);
            }
            Value::HeapStr(_) | Value::InlineStr(_) => {
                let id = self.str(v.as_str().unwrap_or_default());
                asm.str(id);
            }
            Value::Unit => {
                asm.simple(Opcode::Unit);
            }
            Value::Option(None) => {
                asm.simple(Opcode::None);
            }
            Value::Option(Some(inner)) => {
                self.push_literal(asm, inner);
                asm.simple(Opcode::Some);
            }
            Value::List(items) => {
                for item in items.iter() {
                    self.push_literal(asm, item);
                }
                asm.list(items.len() as u32);
            }
            Value::Record(_) => panic!("a record literal needs its type; use Asm::record"),
        }
    }

    /// Append a value to the data pool.
    pub fn data(&mut self, v: &Value) -> Bytes {
        let bytes = v.to_bytes();
        let offset = self.plan.data.len() as u32;
        self.plan.data.to_mut().extend_from_slice(&bytes);
        Bytes {
            offset,
            len: bytes.len() as u32,
        }
    }

    /// An empty data reference.
    pub fn no_data(&self) -> Bytes {
        Bytes {
            offset: self.plan.data.len() as u32,
            len: 0,
        }
    }

    /// A primitive type row.
    pub fn primitive(&mut self, kind: TypeKind) -> TypesId {
        assert!(matches!(
            kind,
            TypeKind::Number | TypeKind::Bool | TypeKind::String | TypeKind::Unit
        ));
        let name = self.str(kind.name());
        self.push_type(TypesRow {
            kind,
            elem: None,
            fields: FieldsRange::default(),
            name,
        })
    }

    /// A string restricted to these finite members. String rows with fields
    /// carry the members as field names (each field has the primitive string type).
    /// Equal member lists share one row.
    pub fn string_enum(&mut self, values: &[String]) -> TypesId {
        let string = self.primitive(TypeKind::String);
        let members: Vec<_> = values.iter().map(|value| self.str(value)).collect();
        if let Some(&id) = self.enums_by.get(&members) {
            return id;
        }
        let start = self.plan.fields.len() as u32;
        let fields = members.iter().map(|&name| FieldsRow { name, ty: string });
        self.plan.fields.extend(fields);
        let name = self.str("enum");
        self.push_type(TypesRow {
            kind: TypeKind::String,
            elem: None,
            fields: FieldsRange {
                start,
                len: members.len() as u32,
            },
            name,
        })
    }

    /// `Option<elem>`.
    pub fn option(&mut self, elem: TypesId) -> TypesId {
        let name = self.str("option");
        self.push_type(TypesRow {
            kind: TypeKind::Option,
            elem: Some(elem),
            fields: FieldsRange::default(),
            name,
        })
    }

    /// `List<elem>`.
    pub fn list(&mut self, elem: TypesId) -> TypesId {
        self.list_with_maximum(elem, None)
    }

    /// A list of at most `maximum` elements when a maximum is supplied.
    pub fn list_with_maximum(
        &mut self,
        elem: TypesId,
        maximum: Option<std::num::NonZeroU32>,
    ) -> TypesId {
        let name = self.str("list");
        self.push_type_with_maximum(
            TypesRow {
                kind: TypeKind::List,
                elem: Some(elem),
                fields: FieldsRange::default(),
                name,
            },
            maximum.map_or(0, std::num::NonZeroU32::get),
        )
    }

    fn push_type(&mut self, row: TypesRow) -> TypesId {
        self.push_type_with_maximum(row, 0)
    }

    fn push_type_with_maximum(&mut self, row: TypesRow, maximum: u32) -> TypesId {
        // Structural interning keeps equal types equal by id, which is what
        // `Record` opcodes and `conforms` compare against.
        self.index_types();
        if let Some(&id) = self.types_by.get(&type_key(&row, maximum)) {
            return id;
        }
        let id = self.plan.append_type(row, maximum);
        self.index_types();
        id
    }

    /// Index the `types` rows not indexed yet, each under its structure.
    fn index_types(&mut self) {
        for i in self.types_indexed..self.plan.types.len() {
            let maximum = self.plan.list_maxima.get(i).map_or(0, |row| row.maximum);
            let (row, id) = (&self.plan.types[i], TypesId(i as u32));
            self.types_by.entry(type_key(row, maximum)).or_insert(id);
            if row.kind == TypeKind::String && row.fields.len != 0 {
                let members = row.fields.iter().map(|f| self.plan.field(f).name);
                self.enums_by.entry(members.collect()).or_insert(id);
            }
        }
        self.types_indexed = self.plan.types.len();
    }

    /// A declared font family and its faces (LLP 1019 D1–D2).
    pub fn font_family(&mut self, name: &str, faces: &[Face<'_>]) -> FamiliesId {
        let start = self.plan.faces.len() as u32;
        for face in faces {
            let source = self.str(face.source);
            self.plan.faces.push(FacesRow {
                source,
                weight: face.weight[0],
                weight_max: face.weight[1],
                stretch_min: face.stretch[0],
                stretch_max: face.stretch[1],
                italic: face.italic,
                optical_min: face.optical[0],
                optical_max: face.optical[1],
            });
        }
        let name = self.str(name);
        self.plan.families.push(FamiliesRow {
            name,
            faces: FacesRange {
                start,
                len: faces.len() as u32,
            },
        });
        FamiliesId(self.plan.families.len() as u32 - 1)
    }

    /// A `@keyframes` rule, its body as CSS text (LLP 1055 D5).
    pub fn keyframes(&mut self, name: &str, css: &str) -> KeyframesId {
        let (name, css) = (self.str(name), self.str(css));
        self.plan.keyframes.push(KeyframesRow { name, css });
        KeyframesId(self.plan.keyframes.len() as u32 - 1)
    }

    /// A declared sound (LLP 1096 D1): its path, its length in frames at its
    /// own rate, its channels and its digest.
    pub fn sound(&mut self, src: &str, frames: u32, rate: u32, channels: u8, digest: &str) {
        let (src, digest) = (self.str(src), self.str(digest));
        self.plan.sounds.push(SoundsRow {
            src,
            frames,
            rate,
            channels,
            digest,
        });
    }

    /// A `@color-profile` (LLP 1100 D3): its dashed name, ICC file and
    /// rendering intent.
    pub fn color_profile(&mut self, name: &str, src: &str, intent: &str) -> ProfilesId {
        let (name, src, intent) = (self.str(name), self.str(src), self.str(intent));
        self.plan.profiles.push(ProfilesRow { name, src, intent });
        ProfilesId(self.plan.profiles.len() as u32 - 1)
    }

    /// One colour `theme` entry (LLP 1095 D4): its name, the role it
    /// overrides (`""` for none) and the colour text it stands for.
    pub fn theme_entry(&mut self, name: &str, role: &str, value: &str) -> ThemeId {
        self.theme_token(name, role, value, 0, &[])
    }

    /// A `theme` entry of `kind` (LLP 1121 D3: 0 a colour, 1 a length, 2 a
    /// number) that varies by the app's axes (D5): its value for every full
    /// tuple, in tuple order; `value` is the default's.
    pub fn theme_token(
        &mut self,
        name: &str,
        role: &str,
        value: &str,
        kind: u8,
        slices: &[&str],
    ) -> ThemeId {
        let (name, role) = (self.str(name), self.str(role));
        // The values wait for `finish`; the empty string stands until then.
        let pending = self.str("");
        let start = self.plan.theme_slices.len() as u32;
        for s in slices {
            self.values.push((
                ValueAt::Slice(self.plan.theme_slices.len()),
                (*s).to_string(),
            ));
            self.plan
                .theme_slices
                .push(ThemeSlicesRow { value: pending });
        }
        self.values
            .push((ValueAt::Theme(self.plan.theme.len()), value.to_string()));
        let value = pending;
        let slices = ThemeSlicesRange {
            start,
            len: slices.len() as u32,
        };
        self.plan.theme.push(ThemeRow {
            name,
            role,
            value,
            kind,
            slices,
        });
        ThemeId(self.plan.theme.len() as u32 - 1)
    }

    /// One app axis (LLP 1121 D5): its name and values, the first the default.
    pub fn axis(&mut self, name: &str, values: &[&str]) {
        let (name, values) = (self.str(name), self.str(&values.join("|")));
        self.plan.axes.push(AxesRow { name, values });
    }

    /// A dial that changes while the app runs, and the derive that gives its value.
    #[cfg(exact_dials)]
    pub fn dial(&mut self, name: &str, value: DerivesId, initial: f64) {
        let name = self.str(name);
        self.plan.dials.push(DialsRow {
            name,
            value,
            initial,
        });
    }

    /// An icon token the plan keeps (LLP 1121 D10): its SF Symbol, the
    /// SVG's viewBox and joined `d`, and the SVG's path, each empty for none.
    pub fn icon(&mut self, name: &str, sf: &str, view_box: &str, path: &str, svg: &str) {
        let row = IconsRow {
            name: self.str(name),
            sf: self.str(sf),
            view_box: self.str(view_box),
            path: crate::IconPathId(self.str(path).0),
            svg: self.str(svg),
        };
        self.plan.icons.push(row);
    }

    /// An ordered CSS font fallback list (one to 64 members).
    pub fn font_stack(&mut self, members: &[(StackMemberKind, Option<FamiliesId>)]) -> StacksId {
        let start = self.plan.stack_members.len() as u32;
        for (kind, family) in members {
            self.plan.stack_members.push(StackMembersRow {
                kind: *kind,
                family: *family,
            });
        }
        self.plan.stacks.push(StacksRow {
            members: StackMembersRange {
                start,
                len: members.len() as u32,
            },
        });
        StacksId(self.plan.stacks.len() as u32 - 1)
    }

    /// A state slot.
    pub fn slot(&mut self, name: &str, ty: TypesId, init: Code) -> SlotsId {
        let name = self.str(name);
        self.plan.slots.push(SlotsRow {
            name,
            ty,
            init,
            owner: None,
            late: false,
            persist: false,
        });
        SlotsId(self.plan.slots.len() as u32 - 1)
    }

    /// One locale's texts, `(key, text)` sorted by key, and its format data
    /// (`""` for none); the first locale is the base. @ref LLP 1060 D3;
    /// LLP 1054.000.003 D6.
    pub fn locale(
        &mut self,
        name: &str,
        rtl: bool,
        format: &str,
        texts: &[(&str, &str)],
    ) -> LocalesId {
        let start = self.plan.texts.len() as u32;
        for (key, text) in texts {
            let key = self.str(key);
            let text = self.str(text);
            self.plan.texts.push(TextsRow { key, text });
        }
        let name = self.str(name);
        let format = self.str(format);
        self.plan.locales.push(LocalesRow {
            name,
            rtl,
            format,
            texts: TextsRange {
                start,
                len: texts.len() as u32,
            },
        });
        LocalesId(self.plan.locales.len() as u32 - 1)
    }

    /// The root slot holding the resolved locale. @ref LLP 1060 D4.
    pub fn set_locale(&mut self, slot: SlotsId) {
        self.plan.locale = Some(slot);
    }

    /// The root slot holding the locale the formatters format in.
    /// @ref LLP 1054.000.003 D6.
    pub fn set_format(&mut self, slot: SlotsId) {
        self.plan.format = Some(slot);
    }

    /// A derive.
    pub fn derive(&mut self, name: &str, ty: TypesId, body: Code) -> DerivesId {
        let name = self.str(name);
        self.plan.derives.push(DerivesRow {
            name,
            ty,
            body,
            owner: None,
            unsettled: false,
        });
        DerivesId(self.plan.derives.len() as u32 - 1)
    }

    /// The subject of a `When` region whose condition is settled as `test`. A publisher finds it by
    /// the derive's name ([`GUARDS`]) and leaves the other arm out.
    pub fn guard(&mut self, test: bool) -> Code {
        let ty = self.primitive(TypeKind::Bool);
        let body = self.constant(&Value::Bool(test));
        let guard = self.derive(GUARDS[usize::from(test)], ty, body);
        let mut asm = Asm::new();
        asm.load_derive(guard);
        self.code(asm)
    }

    /// Mark an executable derive row that evaluates at each read in its owner's frame.
    pub fn set_derive_unsettled(&mut self, id: DerivesId, owner: Option<ArmsId>) {
        let row = &mut self.plan.derives[id.0 as usize];
        row.unsettled = true;
        row.owner = owner;
    }

    /// A resource: a data source name, argument expressions, its shape, and
    /// an optional compiled initial value. With non-empty arguments, also call
    /// `set_resource_initial_args` before `finish` (LLP 1038 D5).
    pub fn resource(
        &mut self,
        name: &str,
        source: &str,
        args: &[Code],
        ty: TypesId,
        initial: Option<&Value>,
    ) -> ResourcesId {
        let args = self.args(args);
        let initial = match initial {
            Some(v) => self.data(v),
            None => self.no_data(),
        };
        let initial_args = if initial.len > 0 && args.len == 0 {
            self.data(&Value::list(Vec::new()))
        } else {
            self.no_data()
        };
        let name = self.str(name);
        let source = self.str(source);
        self.plan.resources.push(ResourcesRow {
            name,
            source,
            args,
            context: 0,
            ty,
            initial,
            initial_args,
            reader: false,
            placeholder: None,
            placeholder_value: self.no_data(),
            each: ArgsRange { start: 0, len: 0 },
            transient: false,
            keep: false,
            gate: ArgsRange { start: 0, len: 0 },
        });
        ResourcesId(self.plan.resources.len() as u32 - 1)
    }

    /// Each send names its source and shares this `option<T>` reply slot (LLP 1016).
    pub fn mutation(&mut self, name: &str, slot: SlotsId, ty: TypesId) -> MutationsId {
        let name = self.str(name);
        self.plan.mutations.push(MutationsRow {
            name,
            slot,
            ty,
            refreshes: MutationRefreshesRange { start: 0, len: 0 },
            then: None,
            mode: MutationMode::Newest,
        });
        MutationsId(self.plan.mutations.len() as u32 - 1)
    }

    /// The action run after each of `mutation`'s answers lands. Set the mode and the failure
    /// action first: an action that receives each reply is the second of two rows.
    /// Without a failure action it is the first one too.
    pub fn set_mutation_then(&mut self, mutation: MutationsId, action: ActionsId) {
        self.plan.mutations[mutation.0 as usize].then = Some(action);
        if self.plan.receives_replies(mutation.0 as usize) {
            let rows = &mut self.plan.mutation_failures;
            if rows.last().is_none_or(|row| row.mutation != mutation) {
                rows.push(MutationFailuresRow { mutation, action });
            }
            rows.push(MutationFailuresRow { mutation, action });
        }
    }

    /// Bind the private action that receives this send's failure.
    pub fn set_mutation_failure(&mut self, mutation: MutationsId, action: ActionsId) {
        self.plan
            .mutation_failures
            .push(MutationFailuresRow { mutation, action });
    }

    /// The scalar type shared by sends and pending reads of this mutation.
    #[cfg(exact_send_keys)]
    pub fn send_key(&mut self, mutation: MutationsId, ty: TypesId) {
        self.plan.send_keys.push(SendKeysRow { mutation, ty });
    }

    /// The list of this field, or this source's whole answer, leaves out the items that do not
    /// match (LLP 1016.005). [`Self::finish`] puts the rows in order.
    #[cfg(exact_skipped_lists)]
    pub fn skip_invalid(&mut self, field: Option<FieldsId>, source: Option<SourcesId>) {
        self.plan
            .skipped_lists
            .push(SkippedListsRow { field, source });
    }

    /// `mutation … queue` (LLP 1092 D1), whose sends wait their turn, or
    /// `mutation … parallel` (LLP 1161.000 D1), whose sends run together.
    pub fn set_mutation_mode(&mut self, mutation: MutationsId, mode: MutationMode) {
        self.plan.mutations[mutation.0 as usize].mode = mode;
    }

    /// Bind refreshes after declaring the resources (LLP 1054.000.000 D1).
    pub fn mutation_refreshes(&mut self, mutation: MutationsId, resources: &[ResourcesId]) {
        let run = resources
            .iter()
            .map(|&resource| MutationRefreshesRow { resource })
            .collect();
        let word = |r: &MutationRefreshesRow| u64::from(r.resource.0);
        let rows = &mut self.plan.mutation_refreshes;
        let start = self.mutation_refreshes_by.share(rows, run, word);
        self.plan.mutations[mutation.0 as usize].refreshes = MutationRefreshesRange {
            start,
            len: resources.len() as u32,
        };
    }

    /// A data-source signature (LLP 1027 D2): the parameter types and the
    /// result type every `resource` and `send` naming `name` agree on.
    pub fn source(&mut self, name: &str, params: &[TypesId], ty: TypesId) -> SourcesId {
        let run = params.iter().map(|&ty| SourceParamsRow { ty }).collect();
        let word = |r: &SourceParamsRow| u64::from(r.ty.0);
        let rows = &mut self.plan.source_params;
        let start = self.source_params_by.share(rows, run, word);
        let name = self.str(name);
        self.plan.sources.push(SourcesRow {
            name,
            params: SourceParamsRange {
                start,
                len: params.len() as u32,
            },
            ty,
        });
        SourcesId(self.plan.sources.len() as u32 - 1)
    }

    /// A native module's name (LLP 1133.002 D13): `source` is answered by
    /// the module through the native slot, not by the app's data.
    #[allow(clippy::too_many_arguments)]
    pub fn module(
        &mut self,
        source: SourcesId,
        interface: (&str, &str),
        declared: &str,
        send: bool,
        live: bool,
        request: &str,
        sync: &str,
        substitute: &str,
    ) {
        let row = ModulesRow {
            source,
            extension: self.str(interface.0),
            package: self.str(interface.1),
            declared: self.str(declared),
            send,
            live,
            request: self.str(request),
            sync: self.str(sync),
            substitute: self.str(substitute),
        };
        self.plan.modules.push(row);
    }

    /// Select a fallback JSON member for this HTTP source's status failures.
    pub fn refusal(&mut self, source: SourcesId, field: &str) {
        let field = self.str(field);
        self.plan.refusals.push(RefusalsRow { source, field });
    }

    /// Keep this HTTP source's answers up to date while a resource reads them.
    pub fn live(&mut self, source: SourcesId) {
        #[cfg(exact_live_reads)]
        self.plan.lives.push(crate::generated::LivesRow { source });
        #[cfg(not(exact_live_reads))]
        {
            let _ = source;
            unreachable!("this product was built without live reads");
        }
    }

    /// A source declared in Contract (LLP 1162.001): the runner answers
    /// `source` with one HTTP request. `params` are its parameters' names, in
    /// order; `headers` its request headers as written; `body` is empty,
    /// `json` or `graphql`.
    #[allow(clippy::too_many_arguments)]
    pub fn fetch(
        &mut self,
        source: SourcesId,
        method: &str,
        url: &str,
        origin: &str,
        params: &[&str],
        headers: &[(&str, &str)],
        body: &str,
        document: &str,
        pointer: &str,
    ) {
        let range = |b: &mut Self, parts: &mut dyn Iterator<Item = (&str, &str)>| {
            let start = b.plan.fetch_parts.len() as u32;
            for (name, value) in parts {
                let row = FetchPartsRow {
                    name: b.str(name),
                    value: b.str(value),
                };
                b.plan.fetch_parts.push(row);
            }
            FetchPartsRange {
                start,
                len: b.plan.fetch_parts.len() as u32 - start,
            }
        };
        let params = range(self, &mut params.iter().map(|p| (*p, "")));
        let headers = range(self, &mut headers.iter().copied());
        let row = FetchesRow {
            source,
            method: self.str(method),
            url: self.str(url),
            origin: self.str(origin),
            params,
            headers,
            body: self.str(body),
            document: self.str(document),
            pointer: self.str(pointer),
        };
        self.plan.fetches.push(row);
    }

    /// A native module's event the root hears (LLP 1133.004 D6): `action`
    /// runs with its arguments.
    pub fn module_event(
        &mut self,
        interface: (&str, &str),
        declared: &str,
        action: ActionsId,
        raised: &str,
        hold: u32,
        budget: u32,
    ) {
        let row = ModuleEventsRow {
            extension: self.str(interface.0),
            package: self.str(interface.1),
            declared: self.str(declared),
            action,
            raised: self.str(raised),
            hold,
            budget,
        };
        self.plan.module_events.push(row);
    }

    /// A `tool` line (LLP 1111 D2): `[additive, idempotent, closed]`, and
    /// the derives of `[returns, fails, available]`. Its face is the
    /// app pass's (`Plan::set_tool_face`).
    pub fn tool(
        &mut self,
        name: &str,
        consequence: &str,
        [additive, idempotent, closed]: [bool; 3],
        description: &str,
        action: ActionsId,
        [returns, fails, available]: [Option<DerivesId>; 3],
    ) {
        let row = ToolsRow {
            name: self.str(name),
            consequence: self.str(consequence),
            additive,
            idempotent,
            closed,
            description: self.str(description),
            action,
            returns,
            fails,
            available,
            face: self.str(""),
        };
        self.plan.tools.push(row);
    }

    /// A run of argument expressions, shared with an equal run.
    pub fn args(&mut self, exprs: &[Code]) -> ArgsRange {
        let run = exprs.iter().map(|&expr| ArgsRow { expr }).collect();
        let word = |r: &ArgsRow| u64::from(r.expr.offset) << 32 | u64::from(r.expr.len);
        let start = self.args_by.share(&mut self.plan.args, run, word);
        ArgsRange {
            start,
            len: exprs.len() as u32,
        }
    }

    /// One dispatch that either opens a picker or returns its selection.
    #[cfg(exact_route_results)]
    pub fn route_result(
        &mut self,
        action: ActionsId,
        receiver: Option<ActionsId>,
        args: ArgsRange,
    ) {
        // Mutation continuations lower after the other actions. Dispatch searches by action.
        let rows = &mut self.plan.route_results;
        let at = rows.partition_point(|row| row.action.0 < action.0);
        rows.insert(
            at,
            RouteResultsRow {
                action,
                receiver,
                args,
            },
        );
    }

    /// An action: parameters, the slots it writes, and its body.
    pub fn action(
        &mut self,
        name: &str,
        params: &[(&str, TypesId)],
        writes: &[SlotsId],
        body: Code,
    ) -> ActionsId {
        let run = (params.iter())
            .map(|&(name, ty)| ParamsRow {
                name: self.str(name),
                ty,
            })
            .collect();
        let word = |r: &ParamsRow| u64::from(r.name.0) << 32 | u64::from(r.ty.0);
        let pstart = self.params_by.share(&mut self.plan.params, run, word);
        let run = writes.iter().map(|&slot| WritesRow { slot }).collect();
        let word = |r: &WritesRow| u64::from(r.slot.0);
        let wstart = self.writes_by.share(&mut self.plan.writes, run, word);
        let name = self.str(name);
        self.plan.actions.push(ActionsRow {
            name,
            params: ParamsRange {
                start: pstart,
                len: params.len() as u32,
            },
            writes: WritesRange {
                start: wstart,
                len: writes.len() as u32,
            },
            body,
        });
        ActionsId(self.plan.actions.len() as u32 - 1)
    }

    /// A sequence with its gate, key, playback arguments and end action (LLP 1125 D2).
    pub fn sequence(&mut self, row: SequencesRow) -> SequencesId {
        self.plan.sequences.push(row);
        SequencesId(self.plan.sequences.len() as u32 - 1)
    }

    /// A region under `parent` (or an arm root when `parent` is `None`),
    /// with `arm_count` arms allocated. Returns the region and its arms.
    #[allow(clippy::too_many_arguments)] // mirrors the row: kind, site (parent, arm, order), two codes, arms
    pub fn region(
        &mut self,
        kind: RegionKind,
        parent: Option<NodesId>,
        arm: Option<ArmsId>,
        order: u32,
        subject: Code,
        key: Code,
        arm_count: u32,
    ) -> (RegionsId, Vec<ArmsId>) {
        let region = RegionsId(self.plan.regions.len() as u32);
        let start = self.plan.arms.len() as u32;
        let mut arms = Vec::with_capacity(arm_count as usize);
        for _ in 0..arm_count {
            self.plan.arms.push(ArmsRow { region });
            arms.push(ArmsId(self.plan.arms.len() as u32 - 1));
        }
        self.plan.regions.push(RegionsRow {
            kind,
            parent,
            arm,
            order,
            subject,
            key,
            arms: ArmsRange {
                start,
                len: arm_count,
            },
        });
        (region, arms)
    }

    /// A canvas node's surface binding: the surface's name in the app's GPU
    /// module and its argument expressions (LLP 1009 D3).
    pub fn surface(&mut self, name: &str, args: &[(&str, Code)]) -> SurfacesId {
        let start = self.plan.surface_args.len() as u32;
        for (name, expr) in args {
            let name = self.str(name);
            self.plan
                .surface_args
                .push(SurfaceArgsRow { name, expr: *expr });
        }
        let args = SurfaceArgsRange {
            start,
            len: args.len() as u32,
        };
        let name = self.str(name);
        let mode = if args.len != 0
            && self
                .plan
                .str(self.plan.surface_args[args.start as usize].name)
                .is_empty()
        {
            SurfaceArgsMode::Positional
        } else {
            SurfaceArgsMode::Named
        };
        self.plan.surfaces.push(SurfacesRow { name, args, mode });
        SurfacesId(self.plan.surfaces.len() as u32 - 1)
    }

    /// Mark an argument of a surface as a colour, whose expression is its constant text.
    /// Mark the arguments in their order.
    #[cfg(exact_surface_colors)]
    pub fn surface_color(&mut self, arg: SurfaceArgsId) {
        self.plan.surface_colors.push(SurfaceColorsRow { arg });
    }

    /// A node with its bindings, handlers, and (for a canvas) its surface.
    #[allow(clippy::too_many_arguments)]
    pub fn node(
        &mut self,
        node_type: u8,
        parent: Option<NodesId>,
        arm: Option<ArmsId>,
        order: u32,
        bindings: &[BindingsRow],
        handlers: &[(EventKind, ActionsId, &[Code])],
        surface: Option<SurfacesId>,
    ) -> NodesId {
        let bstart = self.plan.bindings.len() as u32;
        self.plan.bindings.to_mut().extend_from_slice(bindings);
        let hstart = self.plan.handlers.len() as u32;
        for (event, action, args) in handlers {
            let args = self.args(args);
            self.plan.handlers.push(HandlersRow {
                event: *event,
                action: *action,
                args,
            });
        }
        self.plan.nodes.to_mut().push(NodesRow {
            node_type,
            parent,
            arm,
            order,
            bindings: BindingsRange {
                start: bstart,
                len: bindings.len() as u32,
            },
            handlers: HandlersRange {
                start: hstart,
                len: handlers.len() as u32,
            },
            surface,
        });
        NodesId(self.plan.nodes.len() as u32 - 1)
    }

    /// Node `id`'s host-known state looks (LLP 1121 D8): each `(state,
    /// bindings)`, its rows after every binding so far, in node order (the
    /// node is the last made) and state order, whatever order they came in.
    /// [`LooksRow::held`] and [`LooksRow::up`] read the state.
    pub fn set_looks(&mut self, id: NodesId, looks: &[(u8, Vec<BindingsRow>)]) {
        let mut looks: Vec<_> = looks.iter().collect();
        looks.small_sort_by_key(|(state, _)| *state);
        for (state, bindings) in looks {
            let bstart = self.plan.bindings.len() as u32;
            self.plan.bindings.to_mut().extend_from_slice(bindings);
            self.plan.looks.push(LooksRow {
                node: id,
                state: *state,
                bindings: BindingsRange {
                    start: bstart,
                    len: bindings.len() as u32,
                },
            });
        }
    }

    /// Replace a slot's initializer (declared first, filled once every id exists).
    pub fn set_slot_init(&mut self, id: SlotsId, init: Code) {
        self.plan.slots[id.0 as usize].init = init;
    }

    /// Make a slot owned by an arm's instance — a `for` row, an `if` or
    /// `match` arm: one value per instance, created with it, read and
    /// written through its frame (LLP 1017 P4c).
    pub fn set_slot_owner(&mut self, id: SlotsId, arm: ArmsId) {
        self.plan.slots[id.0 as usize].owner = Some(arm);
    }

    /// Make a root slot initialized at the boot render, after boot
    /// settlement: a child's state used outside every region.
    pub fn set_slot_late(&mut self, id: SlotsId) {
        self.plan.slots[id.0 as usize].late = true;
    }

    /// Declare a root mutation whose request survives interruption.
    #[cfg(exact_kept_mutations)]
    pub fn kept_mutation(&mut self, row: KeptMutationsRow) {
        self.plan.kept_mutations.push(row);
    }

    /// Keep a root slot in the window restoration record.
    #[cfg(exact_restoration_state)]
    pub fn restore_slot(&mut self, slot: SlotsId) {
        self.plan
            .restoration_state
            .push(RestorationStateRow { slot });
    }

    /// Mark a root slot persisted (LLP 1116 D5), or not.
    pub fn set_slot_persist(&mut self, id: SlotsId, persist: bool) {
        self.plan.slots[id.0 as usize].persist = persist;
    }

    /// Replace a derive's body.
    pub fn set_derive_body(&mut self, id: DerivesId, body: Code) {
        self.plan.derives[id.0 as usize].body = body;
    }

    /// Replace a resource's arguments.
    pub fn set_resource_args(&mut self, id: ResourcesId, args: ArgsRange) {
        self.plan.resources[id.0 as usize].args = args;
    }

    /// Store the list and its element key as `[list, key]` (LLP 1017.000 P4c).
    pub fn set_resource_each(&mut self, id: ResourcesId, list: Code, key: Code) {
        let each = self.args(&[list, key]);
        self.plan.resources[id.0 as usize].each = each;
    }

    /// Declare pagination in resource order. The identity expression has no
    /// parameters and the continuation receives the page and optional cursor.
    pub fn resource_pages(
        &mut self,
        resource: ResourcesId,
        cursor_ty: TypesId,
        query_key_expr: Code,
        next_expr: Code,
        max_pages: u32,
    ) {
        self.plan.resource_pages.push(ResourcePagesRow {
            resource,
            cursor_ty,
            query_key_expr,
            next_expr,
            max_pages,
        });
    }

    /// Set the trailing request-context count, after installing arguments.
    /// @ref LLP 1027.005 D6 — zero by default; validated against `args.len`.
    pub fn set_resource_context(&mut self, id: ResourcesId, context: u16) {
        self.plan.resources[id.0 as usize].context = context;
    }

    /// A declared `else empty(…)`'s constant (LLP 1054.000.002 D3).
    pub fn set_resource_placeholder_value(&mut self, id: ResourcesId, v: &Value) {
        let bytes = self.data(v);
        self.plan.resources[id.0 as usize].placeholder_value = bytes;
    }

    /// Replace a resource's compiled initial value.
    pub fn set_resource_initial(&mut self, id: ResourcesId, v: &Value) {
        let bytes = self.data(v);
        self.plan.resources[id.0 as usize].initial = bytes;
    }

    /// The evaluated arguments beside a compiled value, encoded as a list.
    /// @ref LLP 1038 D5 — bake's cache key, including an empty argument list.
    pub fn set_resource_initial_args(&mut self, id: ResourcesId, args: &[Value]) {
        let bytes = self.data(&Value::list(args.to_vec()));
        self.plan.resources[id.0 as usize].initial_args = bytes;
    }

    /// The row whose value shows while `id`'s source hasn't answered (LLP
    /// 1048.003 D6).
    pub fn set_resource_placeholder(&mut self, id: ResourcesId, placeholder: ResourcesId) {
        self.plan.resources[id.0 as usize].placeholder = Some(placeholder);
    }

    /// Mark a resource as one the bake found consulting the store (LLP 1027
    /// D4): its compiled value is the empty-store placeholder.
    pub fn set_resource_reader(&mut self, id: ResourcesId, reader: bool) {
        self.plan.resources[id.0 as usize].reader = reader;
    }

    /// Mark a resource whose answer is never kept across launches (LLP
    /// 1156.005 D4).
    pub fn set_resource_transient(&mut self, id: ResourcesId) {
        self.plan.resources[id.0 as usize].transient = true;
    }

    /// Keep only successful live publications of this surface reader.
    pub fn set_resource_keep(&mut self, id: ResourcesId) {
        self.plan.resources[id.0 as usize].keep = true;
    }

    /// A resource's `when` (LLP 1161.002 D1): the condition under which it is asked.
    pub fn set_resource_gate(&mut self, id: ResourcesId, gate: Code) {
        let range = self.args(&[gate]);
        self.plan.resources[id.0 as usize].gate = range;
    }

    /// A resource's gate, and when it holds its answer: while `mounts` is false it drops its value
    /// and every request in flight. For an app's own source that is the gate itself (LLP 1161.002
    /// D2), else what mounts the owning component (LLP 1191 S4b).
    pub fn set_resource_mount(&mut self, id: ResourcesId, gate: Code, mounts: Code) {
        let range = self.args(&[gate, mounts]);
        self.plan.resources[id.0 as usize].gate = range;
    }

    /// Replace an action's body.
    pub fn set_action_body(&mut self, id: ActionsId, body: Code) {
        self.plan.actions[id.0 as usize].body = body;
    }

    /// A compiled-once component declaration (LLP 1191 S4a).
    pub fn component_def(
        &mut self,
        name: &str,
        arm: ArmsId,
        props: DerivesRange,
    ) -> ComponentDefsId {
        let name = self.str(name);
        self.plan
            .component_defs
            .push(ComponentDefsRow { name, arm, props });
        ComponentDefsId(self.plan.component_defs.len() as u32 - 1)
    }

    /// One use site of a compiled component declaration.
    pub fn component_use(&mut self, mut row: ComponentUsesRow, args: &[Code]) -> ComponentUsesId {
        row.args = self.args(args);
        self.plan.component_uses.push(row);
        ComponentUsesId(self.plan.component_uses.len() as u32 - 1)
    }

    /// Closed-interface frame descriptor for a compiled component def (`LLP 1243.002` D1).
    pub fn component_def_frame(
        &mut self,
        def: ComponentDefsId,
        slots: SlotsRange,
        action_props: ActionsRange,
    ) -> ComponentDefFramesId {
        self.plan.component_def_frames.push(ComponentDefFramesRow {
            def,
            slots,
            action_props,
        });
        ComponentDefFramesId(self.plan.component_def_frames.len() as u32 - 1)
    }

    /// Per-use-site action-prop bindings and optional slot arm (`LLP 1243.002` D1).
    pub fn component_use_frame(
        &mut self,
        use_id: ComponentUsesId,
        actions: &[(ActionsId, &[Code])],
        slot_arm: Option<ArmsId>,
    ) -> ComponentUseFramesId {
        let start = self.plan.component_use_actions.len() as u32;
        for &(target, curried) in actions {
            let curried = self.args(curried);
            self.plan
                .component_use_actions
                .push(ComponentUseActionsRow { target, curried });
        }
        let len = self.plan.component_use_actions.len() as u32 - start;
        self.plan.component_use_frames.push(ComponentUseFramesRow {
            use_id,
            action_args: ComponentUseActionsRange { start, len },
            slot_arm,
        });
        ComponentUseFramesId(self.plan.component_use_frames.len() as u32 - 1)
    }

    /// One slot yield site inside a compiled component body (`LLP 1243.002` D1).
    pub fn component_slot(&mut self, row: ComponentSlotsRow) -> ComponentSlotsId {
        self.plan.component_slots.push(row);
        ComponentSlotsId(self.plan.component_slots.len() as u32 - 1)
    }

    /// The plan, validated.
    pub fn finish(mut self) -> Result<Plan, PlanError> {
        for (at, text) in std::mem::take(&mut self.values) {
            let id = self.str(&text);
            match at {
                ValueAt::Theme(i) => self.plan.theme[i].value = id,
                ValueAt::Slice(i) => self.plan.theme_slices[i].value = id,
            }
        }
        #[cfg(exact_skipped_lists)]
        self.plan.skipped_lists.sort_by_key(|row| {
            (
                row.field.is_none(),
                row.field.map(|f| f.0),
                row.source.map(|s| s.0),
            )
        });
        #[cfg(exact_code_shapes)]
        if self.shares_shapes {
            self.plan.share_code_shapes();
        }
        self.plan.validate()?;
        Ok(self.plan)
    }

    /// Read access while building.
    pub fn plan(&self) -> &Plan {
        &self.plan
    }
}

#[test]
fn colliding_bodies_keep_distinct_ranges_and_reuse_each_one() {
    let mut builder = PlanBuilder::new(0, 0);
    let first = builder.constant(&Value::Number(1.));
    let mut other = Asm::new();
    other.number(2.);
    let bytes = other.finish();
    let key = builder.bodies.hasher().hash_one(&bytes);
    builder.bodies.insert(key, first);

    let second = builder.constant(&Value::Number(2.));
    assert_eq!(builder.plan().code(second), bytes);
    assert_eq!(builder.constant(&Value::Number(1.)), first);
    assert_eq!(builder.constant(&Value::Number(2.)), second);
}

#[test]
fn rejected_code_leaves_the_pool_and_interner_empty() {
    let mut builder = PlanBuilder::new(0, 0);
    let mut asm = Asm::new();
    asm.number(1.);
    assert!(builder.code_if(asm, |_, _| false).is_none());
    assert!(builder.bodies.is_empty());
    assert_eq!(builder.constant(&Value::Number(2.)).offset, 0);
}
