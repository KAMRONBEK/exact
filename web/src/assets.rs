//! Publish referenced local assets under content-hashed names.
use crate::plan::Plan;
use exact_kernel_style::PropId;
use exact_plan::{
    bytecode::{instructions, MAX_VALUE_DEPTH},
    ActionsId, ArmsId, BindingKind, BindingsId, BindingsRow, Code, ComponentUseActionsId,
    ComponentUsesId, HandlersId, NodesId, NodesRow, Opcode, RegionKind, Stdlib, StrId, TypesId,
    Value,
};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
    rc::Rc,
    sync::OnceLock,
};

#[path = "app_head.rs"]
mod head;
#[path = "image_paths.rs"]
pub(crate) mod image_paths;

pub(crate) type FileKey = (u64, u64, i64, i64);

#[derive(PartialEq, Eq, Clone, Copy)]
pub(crate) struct Stamp {
    pub key: FileKey,
    pub len: u64,
    pub is_dir: bool,
}

impl Stamp {
    pub fn read(path: &Path, follow: bool) -> io::Result<Self> {
        #[cfg(unix)]
        let (meta, key) = {
            use std::os::unix::fs::MetadataExt;
            let m = if follow {
                fs::metadata(path)
            } else {
                fs::symlink_metadata(path)
            }?;
            let key = (m.dev(), m.ino(), m.mtime(), m.mtime_nsec());
            (m, key)
        };
        #[cfg(windows)]
        let (meta, key) = {
            use std::os::windows::fs::MetadataExt;
            let (m, (volume, index)) = exact_filesystem::metadata_with_identity(path, follow)?;
            // FILETIME counts 100 ns ticks from 1601. Receipts use Unix seconds and nanoseconds.
            let ticks = m.last_write_time();
            let seconds = (ticks / 10_000_000) as i64 - 11_644_473_600;
            let nanos = (ticks % 10_000_000) as i64 * 100;
            (m, (volume, index, seconds, nanos))
        };
        Ok(Self {
            key,
            len: meta.len(),
            is_dir: meta.is_dir(),
        })
    }
}

#[derive(Clone)]
pub(crate) struct Fingerprint {
    stamp: Stamp,
    pub digest: String,
    /// What the site has for it: one file, or the pieces of a font that is split by script.
    pub files: Vec<Published>,
    font: bool,
    pub dims: Option<Option<(u32, u32)>>,
    /// The file was an icon of the app when it was read.
    icon: bool,
    // A cached stylesheet can be published again without reading its bytes.
    scroll_padding: bool,
}

#[derive(Clone)]
pub(crate) struct Published {
    pub path: String,
    pub digest: String,
    /// The `unicode-range` of a piece of a font. Empty for a whole file.
    pub range: String,
    emitted: Option<Emitted>,
}

#[derive(Clone)]
struct Emitted {
    path: PathBuf,
    stamp: Stamp,
    brotli: Option<usize>,
}

impl Fingerprint {
    /// The file that stands for the asset. Of a font, it has the common characters.
    pub fn published_path(&self) -> &String {
        &self.files[0].path
    }
}

impl Published {
    pub fn reuse(&self, to: &Path) -> std::io::Result<(u64, Option<usize>)> {
        let emitted = self
            .emitted
            .as_ref()
            .ok_or_else(|| std::io::Error::other("the asset has no installed artifact"))?;
        if Stamp::read(&emitted.path, false)? != emitted.stamp {
            return Err(std::io::Error::other("the installed asset changed"));
        }
        fs::hard_link(&emitted.path, to)?;
        Ok((emitted.stamp.len, emitted.brotli))
    }

    pub fn installed(
        &mut self,
        staged: &Path,
        published: PathBuf,
        brotli: Option<usize>,
    ) -> std::io::Result<()> {
        self.emitted = Some(Emitted {
            path: published,
            stamp: Stamp::read(staged, true)?,
            brotli,
        });
        Ok(())
    }
}

pub(crate) type Cache = BTreeMap<String, Fingerprint>;

pub(crate) fn published(assets: &Cache) -> impl Iterator<Item = &Published> + Clone {
    assets.values().flat_map(|asset| &asset.files)
}

/// The fonts that one build encoded, by the digest of the source. A build that emits its page
/// twice encodes each font once.
pub(crate) struct Faces {
    quality: brotlic::Quality,
    jobs: crate::CheckJobs,
    encoded: BTreeMap<String, Vec<Encoded>>,
}

/// One WOFF2 file: a font, or a piece of it.
#[derive(Clone)]
struct Encoded {
    piece: &'static str,
    range: String,
    digest: String,
    file: Vec<u8>,
}

impl Faces {
    /// Only a published site needs the smallest files, which take much longer to make.
    pub fn new(published: bool, jobs: crate::CheckJobs) -> Self {
        let quality = if published {
            brotlic::Quality::best()
        } else {
            brotlic::Quality::worst()
        };
        Self {
            quality,
            jobs,
            encoded: BTreeMap::new(),
        }
    }

    /// Encodes the fonts that this build has not encoded yet, several at a time. Returns how
    /// many bytes that gave.
    fn encode(&mut self, fonts: &[(&str, Fingerprint, Vec<u8>)]) -> Result<usize, String> {
        let known = |font: &Fingerprint| self.encoded.contains_key(&font.digest);
        let new: Vec<_> = fonts.iter().filter(|(_, font, _)| !known(font)).collect();
        let mut pieces = Vec::new();
        for (name, font, bytes) in new {
            let whole = || {
                vec![crate::font_pieces::Piece {
                    name: "",
                    range: String::new(),
                    sfnt: bytes.clone(),
                }]
            };
            let split = crate::font_pieces::split(bytes).unwrap_or_else(whole);
            pieces.extend(split.into_iter().map(|piece| (name, &font.digest, piece)));
        }
        let encoded = crate::output_measure::in_parallel(
            &pieces,
            &self.jobs,
            |(_, _, piece)| piece.sfnt.len(),
            |(_, _, piece)| {
                let file = crate::woff2::encode(&piece.sfnt, self.quality)?;
                Ok::<_, String>((format!("{:x}", Sha256::digest(&file)), file))
            },
        );
        let mut size = 0;
        let mut fonts = BTreeMap::<_, Vec<_>>::new();
        for ((name, source, piece), file) in pieces.into_iter().zip(encoded) {
            let (digest, file) = file.map_err(|why| {
                format!("Cannot encode the font {name} as WOFF2 because {why}. Use a valid TTF or OTF file")
            })?;
            size += file.len();
            fonts.entry(source.clone()).or_default().push(Encoded {
                piece: piece.name,
                range: piece.range,
                digest,
                file,
            });
        }
        self.encoded.extend(fonts);
        Ok(size)
    }
}

#[derive(Default)]
pub(crate) struct Collected {
    pub head: String,
    pub site_head: head::SiteHead,
    pub head_sources: crate::chunk_api::HeadSources,
    pub warnings: Vec<exact_diag::Diagnostic>,
    pub files: BTreeMap<String, Vec<u8>>,
    pub fingerprints: Cache,
    pub templates: BTreeMap<String, crate::projection::props::artwork::Symbol>,
    pub reads: usize,
    pub hashed: usize,
    /// Why the site cannot have an image that a view names, by the name.
    pub refused: BTreeMap<String, String>,
}

impl Collected {
    pub(crate) fn dims(&self) -> BTreeMap<String, (u32, u32)> {
        self.fingerprints
            .iter()
            .filter_map(|(name, fp)| fp.dims.flatten().map(|d| (name.clone(), d)))
            .collect()
    }

    pub(crate) fn urls(&self) -> BTreeMap<String, String> {
        self.fingerprints
            .iter()
            .map(|(name, fp)| (name.clone(), fp.published_path().clone()))
            .collect()
    }
}

/// Content-hashed immutable path for a local `assets/*` file (`LLP 1240.006` D1):
/// `assets/dir/hero.svg` -> `assets/dir/hero.<12hex>.svg`, or `assets/dir/blob.<12hex>` if extensionless.
pub(crate) fn hashed_path(name: &str, digest: &str) -> String {
    let short = &digest[..12.min(digest.len())];
    let (dir, file) = name.split_at(name.rfind('/').map_or(0, |i| i + 1));
    match file.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => {
            format!("{dir}{stem}.{short}.{ext}")
        }
        _ => format!("{name}.{short}"),
    }
}

pub(crate) fn local_asset(source: &str) -> Option<(&str, &str)> {
    let path = source
        .strip_prefix('/')
        .unwrap_or(source)
        .trim_start_matches("./");
    path.starts_with("assets/").then_some(())?;
    Some(path.split_at(path.find(['?', '#']).unwrap_or(path.len())))
}

fn local_asset_literal(s: &str) -> bool {
    local_asset(s).is_some_and(|(name, _)| !name.ends_with('/'))
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
enum CaseTransform {
    #[default]
    Identity,
    Lower,
    Upper,
}

impl CaseTransform {
    fn apply(self, s: &str) -> String {
        match self {
            Self::Identity => s.to_owned(),
            Self::Lower => s.to_lowercase(),
            Self::Upper => s.to_uppercase(),
        }
    }
}

// Keep the traversal order stable when several sources refer to missing files.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Source {
    Derive(u32),
    Slot(u32),
    Resource(u32),
    Region(u16, RegionKind),
    Param(u16),
}

/// Field selections run from the producer outwards. The outermost case conversion wins.
#[derive(Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Projection {
    path: Vec<u16>,
    case: CaseTransform,
}

#[derive(Clone, Default)]
struct AssetFlow {
    /// String literals that may appear in this value (or inside a list/record/option built from it),
    /// excluding literals consumed by comparison/predicate operations. A `Concat` that starts
    /// with a local path leaves only `assets/`.
    strings: BTreeSet<String>,
    /// True when this expression represents a query/fragment suffix (starting with `?` or `#`, or
    /// a concatenation starting with one), used to preserve `lhs` across `lhs + "?v=..."`.
    url_suffix: bool,
    /// True when this expression already holds a local asset path followed by `?` or `#` (either a
    /// literal like `"assets/hero.svg?v="` or a `Concat` with a `url_suffix`), so left-associative
    /// template continuations like `${path}?v=${ver}` preserve `lhs` instead of dropping it.
    has_query_or_fragment: bool,
    /// Per-field flows when this value is constructed by `Opcode::Record` (preserving field
    /// precision for `Opcode::Field` so unrelated record fields like `id`/`note` don't pollute
    /// `ImageSource`).
    fields: BTreeMap<u16, AssetFlow>,
    sources: BTreeSet<(Source, Projection)>,
}

impl AssetFlow {
    fn source(source: Source) -> Rc<Self> {
        Rc::new(Self {
            sources: BTreeSet::from([(source, Projection::default())]),
            ..Self::default()
        })
    }

    fn extend_from(&mut self, other: &Self) {
        self.url_suffix |= other.url_suffix;
        self.has_query_or_fragment |= other.has_query_or_fragment;
        self.strings.extend(other.strings.iter().cloned());
        for (&idx, field_flow) in &other.fields {
            self.fields.entry(idx).or_default().extend_from(field_flow);
        }
        self.sources.extend(other.sources.iter().cloned());
    }

    /// Follow just the selected field of a constructed record. Carry the selection
    /// back to producers whose values are only known when the walker reaches them.
    fn select_field(mut self, index: u16) -> Self {
        let mut selected = self.fields.remove(&index).unwrap_or_default();
        selected.strings.extend(self.strings);
        for (source, mut projection) in self.sources {
            if projection.path.len() < MAX_VALUE_DEPTH as usize {
                projection.path.push(index);
            }
            selected.sources.insert((source, projection));
        }
        selected
    }

    fn clear_url_flags(&mut self) {
        self.url_suffix = false;
        self.has_query_or_fragment = false;
    }

    fn has_any_source(&self) -> bool {
        !self.sources.is_empty() || self.strings.iter().any(|s| local_asset_literal(s))
    }

    fn apply_case(&mut self, case: CaseTransform) {
        if case == CaseTransform::Identity {
            return;
        }
        self.strings = self.strings.iter().map(|s| case.apply(s)).collect();
        self.sources = std::mem::take(&mut self.sources)
            .into_iter()
            .map(|(source, mut projection)| {
                projection.case = case;
                (source, projection)
            })
            .collect();
    }

    /// Once the consumer has selected its path, any remaining field can supply a URL.
    fn project(mut self, projection: &Projection) -> Self {
        for &index in &projection.path {
            self = self.select_field(index);
        }
        self.flatten_fields();
        self.apply_case(projection.case);
        self
    }

    fn flatten_fields(&mut self) {
        for mut field in std::mem::take(&mut self.fields).into_values() {
            field.flatten_fields();
            self.strings.extend(field.strings);
            self.sources.extend(field.sources);
        }
    }
}

fn call_assets(f: Stdlib, stack: &mut Vec<Rc<AssetFlow>>) -> AssetFlow {
    let arity = f.arity();
    let mut args = stack.drain(stack.len().saturating_sub(arity)..);
    // Missing operands precede the values on the stack.
    let mut result = if args.len() == arity {
        args.next().map(Rc::unwrap_or_clone).unwrap_or_default()
    } else {
        AssetFlow::default()
    };
    match f {
        Stdlib::ToLowerCase => result.apply_case(CaseTransform::Lower),
        Stdlib::ToUpperCase => result.apply_case(CaseTransform::Upper),
        Stdlib::ToString => {}
        Stdlib::Concat => {
            for arg in args {
                result.extend_from(&arg);
            }
            result.clear_url_flags();
        }
        Stdlib::Slice
        | Stdlib::First
        | Stdlib::At
        | Stdlib::SortBy
        | Stdlib::Trim
        | Stdlib::Flat => result.clear_url_flags(),
        _ => return AssetFlow::default(),
    }
    result
}

fn collect_value_assets(
    value: &Value,
    field_path: &[u16],
    case: CaseTransform,
    out: &mut Vec<String>,
) {
    match value {
        exact_plan::str_value!() if field_path.is_empty() => {
            out.push(case.apply(value.text()));
        }
        Value::Option(Some(inner)) => collect_value_assets(inner, field_path, case, out),
        Value::Record(fields) if !field_path.is_empty() => {
            if let Some(field) = fields.get(field_path[0] as usize) {
                collect_value_assets(field, &field_path[1..], case, out);
            }
        }
        Value::List(items) | Value::Record(items) => {
            for item in items.iter() {
                collect_value_assets(item, field_path, case, out);
            }
        }
        _ => {}
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Output {
    Slot(u32),
    Argument(ActionsId, u16),
}

struct BodyFlow {
    returned: AssetFlow,
    stored: BTreeMap<Output, AssetFlow>,
}

fn analyze_flow(plan: &Plan, code: Code) -> Option<BodyFlow> {
    let insns = crate::plan::decode(plan, code).ok()?;
    let pc_map: BTreeMap<usize, usize> = insns
        .iter()
        .enumerate()
        .map(|(i, ins)| (ins.pc, i))
        .collect();
    let mut stored: BTreeMap<Output, AssetFlow> = BTreeMap::new();
    let returned = analyze_flow_range(
        plan,
        &insns,
        &pc_map,
        0,
        insns.len(),
        Vec::new(),
        &mut stored,
    );
    Some(BodyFlow { returned, stored })
}

// Branches share the stack prefix and enclosing locals. Joining a value
// with itself cannot add a source, even for a deeply nested record.
fn join_flow_vec(cur: &mut Vec<Rc<AssetFlow>>, incoming: &[Rc<AssetFlow>]) {
    for (old, new) in cur.iter_mut().zip(incoming) {
        if !Rc::ptr_eq(old, new) {
            Rc::make_mut(old).extend_from(new);
        }
    }
    if cur.len() < incoming.len() {
        cur.extend_from_slice(&incoming[cur.len()..]);
    }
}

fn analyze_flow_range(
    plan: &Plan,
    insns: &[exact_plan::bytecode::Instruction],
    pc_map: &BTreeMap<usize, usize>,
    start: usize,
    end: usize,
    init_locals: Vec<Rc<AssetFlow>>,
    stored: &mut BTreeMap<Output, AssetFlow>,
) -> AssetFlow {
    #[cfg(test)]
    let mut visited = BTreeSet::new();
    if start >= end {
        return AssetFlow::default();
    }
    // Plan jumps only go forward. Visit targets in instruction order so every
    // predecessor contributes before we run the shared tail, then drop the join.
    let mut pending = BTreeMap::from([(start, (Vec::new(), init_locals))]);
    let mut returned = AssetFlow::default();
    while let Some((mut idx, (mut stack, mut locals))) = pending.pop_first() {
        while idx < end {
            let mut enqueue = |target, stack: Vec<Rc<AssetFlow>>, locals: Vec<Rc<AssetFlow>>| {
                if target == end {
                    if let Some(top) = stack.last() {
                        returned.extend_from(top);
                    }
                } else if target < end {
                    if let Some((old_stack, old_locals)) = pending.get_mut(&target) {
                        join_flow_vec(old_stack, &stack);
                        join_flow_vec(old_locals, &locals);
                    } else {
                        pending.insert(target, (stack, locals));
                    }
                }
            };
            #[cfg(test)]
            assert!(visited.insert(idx), "revisited asset instruction {idx}");
            let ins = insns[idx];
            let a0 = ins.args[0];
            let mut next_idx = Some(idx + 1);

            match ins.op {
                Opcode::Str => {
                    let mut f = AssetFlow::default();
                    let s = plan.str(StrId(a0 as u32));
                    f.strings.insert(s.to_owned());
                    if local_asset_literal(s) {
                        f.has_query_or_fragment = s.contains(['?', '#']);
                    } else if s.starts_with('?') || s.starts_with('#') {
                        f.url_suffix = true;
                    }
                    stack.push(Rc::new(f));
                }
                Opcode::Some | Opcode::Unwrap => {
                    let mut v = stack.pop().unwrap_or_default();
                    Rc::make_mut(&mut v).clear_url_flags();
                    stack.push(v);
                }
                Opcode::Field => {
                    let v = stack.pop().map(Rc::unwrap_or_clone).unwrap_or_default();
                    stack.push(Rc::new(v.select_field(a0 as u16)));
                }
                Opcode::LoadSlot => stack.push(AssetFlow::source(Source::Slot(a0 as u32))),
                Opcode::LoadDerive => stack.push(AssetFlow::source(Source::Derive(a0 as u32))),
                Opcode::LoadResource => stack.push(AssetFlow::source(Source::Resource(a0 as u32))),
                Opcode::LoadParam => stack.push(AssetFlow::source(Source::Param(a0 as u16))),
                Opcode::LoadItem => stack.push(AssetFlow::source(Source::Region(
                    a0 as u16,
                    RegionKind::Each,
                ))),
                Opcode::LoadBound => stack.push(AssetFlow::source(Source::Region(
                    a0 as u16,
                    RegionKind::Match,
                ))),
                Opcode::Record => {
                    let count = plan.type_(TypesId(a0 as u32)).fields.len as usize;
                    let mut fields = BTreeMap::new();
                    for fi in (0..count).rev() {
                        if let Some(mut v) = stack.pop().map(Rc::unwrap_or_clone) {
                            v.clear_url_flags();
                            fields.insert(fi as u16, v);
                        }
                    }
                    stack.push(Rc::new(AssetFlow {
                        fields,
                        ..AssetFlow::default()
                    }));
                }
                Opcode::List => {
                    let mut merged = AssetFlow::default();
                    for _ in 0..(a0 as usize) {
                        if let Some(v) = stack.pop() {
                            merged.extend_from(&v);
                        }
                    }
                    merged.clear_url_flags();
                    stack.push(Rc::new(merged));
                }
                Opcode::Concat => {
                    let rhs = stack.pop().unwrap_or_default();
                    let mut lhs = stack.pop().unwrap_or_default();
                    // A joined value can be both a suffix on one branch and a
                    // complete asset URL on another. Keep both possibilities.
                    if lhs.has_query_or_fragment || (rhs.url_suffix && lhs.has_any_source()) {
                        Rc::make_mut(&mut lhs).has_query_or_fragment = true;
                        stack.push(lhs);
                    } else if lhs.url_suffix {
                        // `"?v=" + version` remains a URL suffix for an outer `${icon}${suffix}`.
                        stack.push(Rc::new(AssetFlow {
                            url_suffix: true,
                            ..AssetFlow::default()
                        }));
                    } else {
                        // Keep the folder of a joined path. It names no file to collect.
                        let local = lhs.strings.iter().any(|s| local_asset(s).is_some());
                        stack.push(Rc::new(AssetFlow {
                            strings: local.then(|| "assets/".into()).into_iter().collect(),
                            ..AssetFlow::default()
                        }));
                    }
                }
                Opcode::StoreSlot => {
                    let v = stack.pop().unwrap_or_default();
                    stored
                        .entry(Output::Slot(a0 as u32))
                        .or_default()
                        .extend_from(&v);
                }
                Opcode::CallActionProp => {
                    for i in (0..ins.args[1] as u16).rev() {
                        if let Some(arg) = stack.pop() {
                            stored
                                .entry(Output::Argument(ActionsId(a0 as u32), i))
                                .or_default()
                                .extend_from(&arg);
                        }
                    }
                }
                Opcode::BindLocal => {
                    locals.push(stack.pop().unwrap_or_default());
                }
                Opcode::LoadLocal => {
                    stack.push(locals.get(a0 as usize).cloned().unwrap_or_default());
                }
                Opcode::DropLocal => {
                    locals.pop();
                }
                Opcode::Return => {
                    if let Some(top) = stack.pop() {
                        returned.extend_from(&top);
                    }
                    next_idx = None;
                }
                Opcode::Jump => {
                    let target = pc_map.get(&(a0 as usize)).copied().unwrap_or(end);
                    enqueue(target, stack, locals);
                    break;
                }
                Opcode::JumpIfFalse | Opcode::JumpIfNone => {
                    if ins.op == Opcode::JumpIfFalse {
                        stack.pop();
                    }
                    let target = pc_map.get(&(a0 as usize)).copied().unwrap_or(end);
                    enqueue(target, stack.clone(), locals.clone());
                }
                Opcode::Map | Opcode::Filter => {
                    let list_flow = stack.pop().unwrap_or_default();
                    let cb_end = pc_map.get(&(a0 as usize)).copied().unwrap_or(end);
                    let mut cb_locals = locals.clone();
                    cb_locals.push(list_flow.clone());
                    cb_locals.push(Rc::default());
                    let cb_out =
                        analyze_flow_range(plan, insns, pc_map, idx + 1, cb_end, cb_locals, stored);
                    stack.push(if ins.op == Opcode::Filter {
                        list_flow
                    } else {
                        Rc::new(cb_out)
                    });
                    next_idx = Some(cb_end);
                }
                // Each pair is a name and its value.
                Opcode::NativeProps => {
                    let mut merged = AssetFlow::default();
                    for _ in 0..a0 as usize {
                        merged.extend_from(&stack.pop().unwrap_or_default());
                        stack.pop();
                    }
                    merged.clear_url_flags();
                    stack.push(Rc::new(merged));
                }
                Opcode::Call => {
                    let Some(f) = Stdlib::from_wire(a0 as u8) else {
                        stack.push(Rc::default());
                        idx += 1;
                        continue;
                    };
                    let out = call_assets(f, &mut stack);
                    stack.push(Rc::new(out));
                }
                _ => {
                    let (pop, produces) = plan.stack_effect(&ins).expect("calls handled above");
                    stack.truncate(stack.len().saturating_sub(pop));
                    if produces {
                        stack.push(Rc::default());
                    }
                }
            }

            match next_idx {
                None => break,
                Some(next) if next >= end => {
                    if let Some(top) = stack.last() {
                        returned.extend_from(top);
                    }
                    break;
                }
                Some(next) => {
                    if let Some((other_stack, other_locals)) = pending.remove(&next) {
                        join_flow_vec(&mut stack, &other_stack);
                        join_flow_vec(&mut locals, &other_locals);
                    }
                    idx = next;
                }
            }
        }
    }

    returned
}

type ActionStores = OnceLock<BTreeMap<Output, AssetFlow>>;

#[derive(Default)]
pub(crate) struct SourceIndex {
    writers: BTreeMap<Output, Vec<u32>>,
    // Different image and colour bindings can read the same action. Only
    // the field selection and the caller depend on the binding.
    stores: OnceLock<Box<[ActionStores]>>,
    handlers: BTreeMap<ActionsId, Vec<(NodesId, HandlersId)>>,
    slots: BTreeMap<ActionsId, Vec<(ComponentUsesId, usize, ComponentUseActionsId)>>,
    uses: BTreeMap<exact_plan::ComponentDefsId, Vec<ComponentUsesId>>,
}

impl SourceIndex {
    fn new(plan: &Plan) -> Self {
        #[cfg(test)]
        crate::census::record_visit(&plan.facts.publication_work.asset_indexes);
        let mut index = Self::default();
        for (aid, action) in plan.actions.iter().enumerate() {
            let mut record = |output| index.writers.entry(output).or_default().push(aid as u32);
            for w in action.writes.iter() {
                record(Output::Slot(plan.writes[w.0 as usize].slot.0));
            }
            let code = plan.code(action.body);
            let implicit = action.writes.is_empty();
            if !implicit && !code.contains(&(Opcode::CallActionProp as u8)) {
                continue;
            }
            for ins in instructions(code).flatten() {
                let id = ins.args[0] as u32;
                if ins.op == Opcode::StoreSlot && implicit {
                    record(Output::Slot(id));
                } else if ins.op == Opcode::CallActionProp {
                    for arg in 0..ins.args[1] as u16 {
                        record(Output::Argument(ActionsId(id), arg));
                    }
                }
            }
        }
        for (site, node) in plan.view_nodes() {
            for hid in node.handlers.iter() {
                let entry = index.handlers.entry(plan.handler(hid).action);
                entry.or_default().push((NodesId(site as u32), hid));
            }
        }
        for uf in &plan.component_use_frames {
            for (slot_idx, act_id) in uf.action_args.iter().enumerate() {
                let action = plan.component_use_action(act_id).target;
                let entry = index.slots.entry(action);
                entry.or_default().push((uf.use_id, slot_idx, act_id));
            }
        }
        for (idx, u) in plan.component_uses.iter().enumerate() {
            let uses = index.uses.entry(u.def).or_default();
            uses.push(ComponentUsesId(idx as u32));
        }
        index
    }
}

type Visit<T> = (T, Option<ArmsId>, Option<ComponentUsesId>, Projection);

struct AssetWalker<'a, 'b> {
    plan: &'a Plan<'b>,
    sources: &'a SourceIndex,
    out: Vec<String>,
    seen_code: BTreeSet<Visit<(u32, u32)>>,
    seen_slots: BTreeSet<(u32, Projection)>,
    seen_derives: BTreeSet<(u32, Option<ComponentUsesId>, Projection)>,
    seen_resources: BTreeSet<(u32, Projection)>,
    seen_regions: BTreeSet<(u32, Option<ComponentUsesId>, Projection)>,
    seen_action_params: BTreeSet<(u32, u16, Option<ComponentUsesId>, Projection)>,
    #[cfg(test)]
    visits: tests::Visits,
    queue: Vec<Visit<Code>>,
}

impl<'a, 'b> AssetWalker<'a, 'b> {
    fn new(plan: &'a Plan<'b>, seeds: &[(Code, Option<ArmsId>)]) -> Self {
        let sources = &plan.facts.view.asset_sources;
        Self {
            plan,
            sources: sources.get_or_init(|| SourceIndex::new(plan)),
            out: Vec::new(),
            seen_code: BTreeSet::new(),
            seen_slots: BTreeSet::new(),
            seen_derives: BTreeSet::new(),
            seen_resources: BTreeSet::new(),
            seen_regions: BTreeSet::new(),
            seen_action_params: BTreeSet::new(),
            #[cfg(test)]
            visits: tests::Visits::default(),
            queue: seeds
                .iter()
                .map(|&(code, arm)| (code, arm, None, Projection::default()))
                .collect(),
        }
    }

    /// Slot fills inherit the caller's scope. Only lexical regions consume depth.
    fn scope_region(&self, arm: Option<ArmsId>, depth: u16) -> Option<exact_plan::RegionsId> {
        self.plan
            .lexical_arms(arm)
            .get(depth as usize)
            .map(|&(_, rid)| rid)
    }

    fn enqueue_action_param(
        &mut self,
        action_id: ActionsId,
        param_idx: u16,
        projection: &Projection,
        flows: &mut Vec<(AssetFlow, Option<ArmsId>, Option<ComponentUsesId>)>,
    ) {
        let sources = self.sources;
        let mut pending = vec![(action_id, param_idx, None, projection.clone())];
        while let Some((aid, pidx, active_use, projection)) = pending.pop() {
            let key = (aid.0, pidx, active_use, projection.clone());
            if !self.seen_action_params.insert(key) {
                continue;
            }
            for (caller, flow) in self.outputs(Output::Argument(aid, pidx), &projection) {
                for (source, selection) in &flow.sources {
                    if let Source::Param(index) = source {
                        pending.push((caller, *index, active_use, selection.clone()));
                    }
                }
                flows.push((flow, None, active_use));
            }
            for &(site, hid) in sources.handlers.get(&aid).into_iter().flatten() {
                #[cfg(test)]
                {
                    self.visits.handlers += 1;
                }
                if let Some(arg) = self.plan.handler(hid).args.iter().nth(pidx as usize) {
                    self.queue.push((
                        self.plan.arg(arg).expr,
                        self.plan.node(site).arm,
                        active_use,
                        projection.clone(),
                    ));
                }
            }
            for &(use_id, slot_idx, act_id) in sources.slots.get(&aid).into_iter().flatten() {
                #[cfg(test)]
                {
                    self.visits.action_slots += 1;
                }
                let u = self.plan.component_use(use_id);
                let ua = self.plan.component_use_action(act_id);
                if let Some(arg) = ua.curried.iter().nth(pidx as usize) {
                    self.queue.push((
                        self.plan.arg(arg).expr,
                        self.plan.caller_arm(u),
                        None,
                        projection.clone(),
                    ));
                } else if let Some(prop_action) = self
                    .plan
                    .def_frame(u.def)
                    .and_then(|df| df.action_props.iter().nth(slot_idx))
                {
                    // A forwarded handler reads the value props of this use alone.
                    pending.push((
                        prop_action,
                        pidx - ua.curried.len as u16,
                        Some(use_id),
                        projection.clone(),
                    ));
                }
            }
        }
    }

    fn derive(&mut self, id: u32, context: Option<ComponentUsesId>, projection: Projection) {
        let plan = self.plan;
        let prop = plan.component_prop(id);
        let context =
            context.filter(|&uid| prop.is_none_or(|(def, _)| plan.component_use(uid).def == def));
        if !self.seen_derives.insert((id, context, projection.clone())) {
            return;
        }
        if let Some((def, index)) = prop {
            let uses = match &context {
                Some(uid) => std::slice::from_ref(uid),
                None => self.sources.uses.get(&def).map_or(&[][..], Vec::as_slice),
            };
            for &uid in uses {
                #[cfg(test)]
                {
                    self.visits.uses += 1;
                }
                let u = plan.component_use(uid);
                if let Some(arg) = u.args.iter().nth(index as usize) {
                    let arm = self.plan.caller_arm(u);
                    self.queue
                        .push((plan.arg(arg).expr, arm, None, projection.clone()));
                }
            }
        } else if let Some(d) = plan.derives.get(id as usize) {
            self.queue.push((d.body, d.owner, context, projection));
        }
    }

    fn resource(&mut self, mut id: u32, projection: Projection) {
        while self.seen_resources.insert((id, projection.clone())) {
            let Some(r) = self.plan.resources.get(id as usize) else {
                break;
            };
            for bytes in [r.initial, r.placeholder_value] {
                if bytes.len != 0 {
                    if let Ok(v) = Value::from_bytes(self.plan.bytes(bytes)) {
                        collect_value_assets(&v, &projection.path, projection.case, &mut self.out);
                    }
                }
            }
            let Some(next) = r.placeholder else {
                break;
            };
            id = next.0;
        }
    }

    fn outputs(&self, output: Output, projection: &Projection) -> Vec<(ActionsId, AssetFlow)> {
        let plan = self.plan;
        self.sources
            .writers
            .get(&output)
            .into_iter()
            .flatten()
            .filter_map(|&aid| {
                let actions = self
                    .sources
                    .stores
                    .get_or_init(|| (0..plan.actions.len()).map(|_| OnceLock::new()).collect());
                let stores = actions[aid as usize].get_or_init(|| {
                    #[cfg(test)]
                    crate::census::record_visit(&plan.facts.publication_work.asset_writers);
                    analyze_flow(plan, plan.actions[aid as usize].body)
                        .map(|body| body.stored)
                        .unwrap_or_default()
                });
                let flow = stores.get(&output)?;
                Some((ActionsId(aid), flow.clone().project(projection)))
            })
            .collect()
    }

    fn slot(
        &mut self,
        id: u32,
        projection: Projection,
        pending: &mut Vec<(AssetFlow, Option<ArmsId>, Option<ComponentUsesId>)>,
    ) {
        if !self.seen_slots.insert((id, projection.clone())) {
            return;
        }
        let plan = self.plan;
        let slot = plan.slots.get(id as usize);
        if let Some(slot) = slot {
            self.queue
                .push((slot.init, slot.owner, None, projection.clone()));
        }
        for (aid, write) in self.outputs(Output::Slot(id), &projection) {
            for (source, selection) in &write.sources {
                if let Source::Param(index) = source {
                    self.enqueue_action_param(aid, *index, selection, pending);
                }
            }
            pending.push((write, slot.and_then(|s| s.owner), None));
        }
    }

    fn follow(&mut self, flow: AssetFlow, arm: Option<ArmsId>, context: Option<ComponentUsesId>) {
        let mut pending = vec![(flow, arm, context)];
        while let Some((flow, arm, context)) = pending.pop() {
            self.out.extend(flow.strings);
            for (source, projection) in flow.sources {
                match source {
                    Source::Derive(id) => self.derive(id, context, projection),
                    Source::Resource(id) => self.resource(id, projection),
                    Source::Region(depth, expected) => {
                        let Some(rid) = self.scope_region(arm, depth) else {
                            continue;
                        };
                        let region = self.plan.region(rid);
                        let key = (rid.0, context, projection.clone());
                        if region.kind == expected && self.seen_regions.insert(key) {
                            let outer = region.arm;
                            self.queue
                                .push((region.subject, outer, context, projection));
                        }
                    }
                    Source::Slot(id) => self.slot(id, projection, &mut pending),
                    // A slot write resolves its parameters while the action is in scope.
                    Source::Param(_) => {}
                }
            }
        }
    }

    fn run(&mut self) -> Vec<String> {
        while let Some((code, arm, context, projection)) = self.queue.pop() {
            let key = ((code.offset, code.len), arm, context, projection.clone());
            if code.len != 0 && self.seen_code.insert(key) {
                if let Some(body) = analyze_flow(self.plan, code) {
                    self.follow(body.returned.project(&projection), arm, context);
                }
            }
        }
        std::mem::take(&mut self.out)
    }
}

/// Collect local `assets/...` string literals reachable from dynamic `ImageSource` bindings
/// (including through derives, compiled-once component props, slots and their action/action-prop
/// writes, resources, and enclosing `Each`/`Match` collection subjects), without scanning
/// unrelated UI text in `plan.strings` or treating template-concatenation fragments
/// (like `"/assets/product/"` in `` `${base}/assets/product/${id}` ``) as standalone local files.
fn dynamic_asset_sources(plan: &Plan, seeds: &[(Code, Option<ArmsId>)]) -> Vec<String> {
    let mut sources = AssetWalker::new(plan, seeds).run();
    sources.retain(|s| local_asset_literal(s));
    sources
}

/// Whether the binding is the source of a player, or of a `source` in it.
fn media_source(node: &NodesRow, binding: &BindingsRow) -> bool {
    binding.id == PropId::Src as u16
        && node.node_type != exact_kernel_style::NodeType::WebView as u8
}

/// The files under `assets/` that the pictures and players of a plan name, each with the node
/// and the binding that names it.
pub fn named_files(plan: &exact_plan::Plan) -> Vec<(NodesId, BindingsId, String)> {
    let plan = &Plan::new(plan);
    let mut files = Vec::new();
    for (id, node) in (0..).map(NodesId).zip(plan.nodes.iter()) {
        for at in node.bindings.iter() {
            let binding = plan.binding(at);
            let shown = [
                PropId::ImageSource,
                PropId::ImagePlaceholder,
                PropId::Poster,
                PropId::MediaArtwork,
            ];
            if binding.kind != BindingKind::Prop
                || !(shown.iter().any(|&prop| binding.id == prop as u16)
                    || media_source(&node, &binding))
            {
                continue;
            }
            let names = dynamic_asset_sources(plan, &[(binding.expr, node.arm)]);
            let names = names.iter().filter_map(|name| Some(local_asset(name)?.0));
            files.extend(
                BTreeSet::from_iter(names)
                    .into_iter()
                    .map(|name| (id, at, name.into())),
            );
        }
    }
    files
}

/// Every string literal that can become the value of an expression read in `arm`.
pub(crate) fn literals(plan: &Plan, code: Code, arm: Option<ArmsId>) -> BTreeSet<String> {
    AssetWalker::new(plan, &[(code, arm)])
        .run()
        .into_iter()
        .collect()
}

/// The file of a source that names a picture which `writeImage` can copy.
pub(crate) fn picture(source: &str) -> Option<&str> {
    let (name, _) = local_asset(source)?;
    let (_, kind) = name.rsplit_once('.')?;
    let kinds = ["png", "jpg", "jpeg", "webp", "gif", "avif"];
    kinds
        .iter()
        .any(|k| k.eq_ignore_ascii_case(kind))
        .then_some(name)
}

/// Follow only AtomFace.icon through list literals, state and action writes.
pub(crate) fn atom_icons(plan: &Plan) -> BTreeSet<String> {
    let seeds: Vec<_> = plan
        .view_nodes()
        .filter_map(|(_, node)| {
            let faces = crate::plan::first_prop(plan, &node, PropId::AtomFaces)?;
            if !crate::regions::emitted_node(plan, &node) {
                return None;
            }
            Some((faces.expr, node.arm))
        })
        .collect();
    if seeds.is_empty() {
        return BTreeSet::new();
    }
    let mut walker = AssetWalker::new(plan, &seeds);
    let icon = exact_kernel_style::decorations::ATOM_FACE_FIELDS
        .iter()
        .position(|name| *name == "icon")
        .expect("AtomFace has an icon field");
    for (_, _, _, projection) in &mut walker.queue {
        projection.path.push(icon as u16);
    }
    walker.run().into_iter().filter(|s| !s.is_empty()).collect()
}

/// The images that the markers of a map can show.
pub(crate) fn map_images(plan: &Plan) -> Vec<String> {
    let map = |node: &_| crate::modules::native_view_tag(plan, node) == Some("exact-map");
    let nodes = plan.view_nodes().filter(|(_, node)| map(node));
    let seeds: Vec<_> = nodes
        .filter_map(|(_, node)| {
            let props = crate::plan::first_prop(plan, &node, PropId::NativeViewProps)?;
            Some((props.expr, node.arm))
        })
        .collect();
    let mut images = AssetWalker::new(plan, &seeds).run();
    images.retain(|s| s.starts_with("symbol:sf/") || local_asset_literal(s));
    images
}

pub(crate) fn collect(
    plan: &Plan,
    app: &Path,
    manifest: Option<&serde_json::Value>,
    templates: &serde_json::Value,
    installed: Option<&Cache>,
    emit: bool,
    faces: &mut Faces,
    resolve: &mut crate::ResolveInput,
) -> Result<Collected, String> {
    let mut result = Collected::default();
    let mut sources = Vec::new();
    // An image or atom can read a template name that looks like a path. Image choices are
    // walked apart from those of a video.
    let template = |source: &str| templates.get(source).is_some();
    let mut computed = BTreeSet::new();
    let mut dynamic_seeds: [Vec<(Code, Option<ArmsId>)>; 2] = Default::default();
    for (_, node) in plan.view_nodes() {
        for binding in crate::plan::bindings(plan, &node) {
            let is_media_src = media_source(&node, &binding);
            if binding.kind != BindingKind::Prop
                || !(binding.id == PropId::ImageSource as u16
                    || binding.id == PropId::HeadImage as u16 && manifest.is_some()
                    || binding.id == PropId::Poster as u16
                    || binding.id == PropId::ImagePlaceholder as u16
                    || binding.id == PropId::MediaArtwork as u16
                    || is_media_src)
            {
                continue;
            }
            let named = templates.is_object() && binding.id == PropId::ImageSource as u16;
            match crate::lowering::text(plan, binding.expr) {
                Ok(Some(source)) if named && template(&source) => {}
                Ok(Some(source)) => sources.push(source),
                _ => {
                    dynamic_seeds[usize::from(named)].push((binding.expr, node.arm));
                    if is_media_src {
                        continue;
                    }
                    let value = crate::bindings::initial(plan, binding.expr);
                    if let Some((name, _)) = value
                        .as_ref()
                        .and_then(Value::as_str)
                        .filter(|source| !named || !template(source))
                        .and_then(local_asset)
                    {
                        computed.insert(name.to_owned());
                    }
                }
            }
        }
    }
    for (named, seeds) in dynamic_seeds.iter().enumerate() {
        if !seeds.is_empty() {
            // A path can carry a query that the walk leaves out, so a file of that name counts.
            sources.extend(
                dynamic_asset_sources(plan, seeds)
                    .into_iter()
                    .filter(|source| {
                        named == 0
                            || !template(source)
                            || local_asset(source)
                                .is_some_and(|(name, _)| resolve(&app.join(name)).is_ok())
                    }),
            );
        }
    }
    sources.extend(
        plan.facts
            .replies
            .icons
            .iter()
            .filter(|s| !template(s) && local_asset_literal(s))
            .cloned(),
    );
    for image in map_images(plan) {
        if image.starts_with("symbol:") {
            return Err(format!(
                "{image} is an SF Symbol, which only a map on iOS and macOS draws; give the marker an image under assets/ on the web"
            ));
        }
        sources.push(image);
    }
    if crate::modules::copies_pictures(plan) {
        // `writeImage` takes a computed name too, so each picture that the app names in full counts.
        let named = plan.strings.iter().filter_map(|s| picture(s));
        computed.extend(named.map(str::to_owned));
        let listed = manifest.map(|_| contract::Manifest::read(app)?.assets(app, "web"));
        computed.extend(
            listed
                .transpose()?
                .into_iter()
                .flatten()
                .filter(|s| picture(s).is_some()),
        );
    }
    let fonts: BTreeSet<_> = plan
        .faces
        .iter()
        .filter_map(|face| local_asset(plan.str(face.source)).map(|(name, _)| name))
        .collect();
    let icons: BTreeSet<_> = manifest
        .and_then(|m| m["icons"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|icon| local_asset(icon["src"].as_str()?))
        .map(|(name, _)| name)
        .collect();
    // The fingerprint and the bytes of a file, unless the site already has it.
    let mut read = |result: &mut Collected, name: &str, required: bool| {
        if result.fingerprints.contains_key(name) {
            return Ok(None);
        }
        if name
            .split('/')
            .any(|p| p.is_empty() || p == "." || p == "..")
        {
            if !required {
                return Ok(None);
            }
            return Err(format!(
                "Local asset {name} needs a path without empty or dot segments"
            ));
        }
        let path = resolve(&app.join(name));
        // A computed URL may instead reach a published file through a redirect.
        if !required
            && path
                .as_ref()
                .is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
        {
            return Ok(None);
        }
        let path = path.map_err(|e| {
            format!("Cannot open local asset {name}: {e}; add it to the app or correct its source")
        })?;
        if !path.starts_with(app) {
            return Err(format!(
                "Local asset {name} escapes the app; put its bytes inside the app directory"
            ));
        }
        let refused = |error: std::io::Error| {
            format!("Cannot read local asset {name}: {error}; restore its readable bytes")
        };
        let stamp = Stamp::read(&path, true).map_err(refused)?;
        let (font, icon) = (fonts.contains(name), icons.contains(name));
        let prior = installed
            .and_then(|assets| assets.get(name))
            .filter(|asset| asset.font == font);
        if let Some(previous) = prior.filter(|asset| {
            let kept = |file: &Published| file.emitted.as_ref().is_some_and(|e| e.path.exists());
            // The icons are decoded only after a read, so an image that becomes one is read again.
            let checked = asset.icon || !icon;
            asset.stamp == stamp
                && asset.dims.is_some()
                && checked
                && (!emit || asset.files.iter().all(kept))
        }) {
            result.fingerprints.insert(name.into(), previous.clone());
            return Ok(None);
        }
        let bytes = fs::read(&path).map_err(refused)?;
        if Stamp::read(&path, true).map_err(refused)? != stamp {
            return Err(format!(
                "Local asset {name} changed while reading it; save the asset and retry"
            ));
        }
        result.reads += 1;
        result.hashed += bytes.len();
        let digest = format!("{:x}", Sha256::digest(&bytes));
        let same = prior.filter(|asset| asset.digest == digest);
        let files = same.map_or_else(
            || {
                vec![Published {
                    path: hashed_path(name, &digest),
                    digest: digest.clone(),
                    range: String::new(),
                    emitted: None,
                }]
            },
            |asset| asset.files.clone(),
        );
        let file = Fingerprint {
            stamp,
            digest,
            files,
            font,
            dims: Some(crate::img_dims::decode(&bytes)),
            icon,
            scroll_padding: name.ends_with(".css")
                && head::scroll_padding(&String::from_utf8_lossy(&bytes).to_ascii_lowercase()),
        };
        Ok(Some((file, bytes)))
    };
    let publish = |result: &mut Collected, name: &str, file: Fingerprint, bytes: Vec<Vec<u8>>| {
        if emit {
            let files = file.files.iter().map(|file| file.path.clone());
            result.files.extend(files.zip(bytes));
        }
        result.fingerprints.insert(name.into(), file);
    };
    let mut pending = Vec::new();
    for name in &fonts {
        let font = read(&mut result, name, true)?;
        pending.extend(font.map(|(file, bytes)| (*name, file, bytes)));
    }
    result.hashed += faces.encode(&pending)?;
    for (name, mut font, _) in pending {
        // The build record tracks the source. The URL and artifact identify the served bytes.
        let encoded = &faces.encoded[&font.digest];
        let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
        let installed = std::mem::take(&mut font.files);
        let files = encoded.iter().map(|encoded| {
            let piece = if encoded.piece.is_empty() { "" } else { "." };
            let file = format!("{stem}{piece}{}.woff2", encoded.piece);
            let path = hashed_path(&file, &encoded.digest);
            let before = installed.iter().find(|file| file.path == path);
            Published {
                emitted: before.and_then(|file| file.emitted.clone()),
                path,
                digest: encoded.digest.clone(),
                range: encoded.range.clone(),
            }
        });
        font.files = files.collect();
        let bytes = encoded.iter().map(|encoded| encoded.file.clone());
        publish(&mut result, name, font, bytes.collect());
    }
    let mut collect = |result: &mut Collected, name: &str, required: bool| {
        if let Some((file, bytes)) = read(result, name, required)? {
            publish(result, name, file, vec![bytes]);
        }
        Ok::<_, String>(())
    };
    let mut add = |result: &mut Collected, name: &str| collect(result, name, true);
    if let Some(m) = manifest {
        head::emit(plan, m, &mut result, &mut add)?;
    }
    for (name, value) in templates.as_object().into_iter().flatten() {
        let file = value
            .as_str()
            .expect("the manifest admits local template paths");
        add(&mut result, file)?;
        let asset = &result.fingerprints[file];
        let dims = asset
            .dims
            .flatten()
            .ok_or_else(|| format!("Image template {file} needs a width and height in pixels"))?;
        let url = format!(
            "{}{}",
            crate::embed_build::root(plan),
            asset.published_path()
        );
        let art = crate::projection::props::artwork::template(&url, dims);
        result.templates.insert(name.clone(), art);
    }
    for file in icon_files(plan) {
        add(&mut result, &file)?;
    }
    for (name, _) in sources.iter().map(String::as_str).filter_map(local_asset) {
        // Each image can be wrong by itself, and so can the pages that do not use it.
        if let Err(why) = add(&mut result, name) {
            result.refused.insert(name.to_owned(), why);
        }
    }
    for sound in crate::commands::played_sounds(plan) {
        add(&mut result, plan.str(sound.src))?;
    }
    for name in &computed {
        collect(&mut result, name, false)?;
    }
    Ok(result)
}

pub(crate) fn icon_files(plan: &exact_plan::Plan) -> impl Iterator<Item = String> + '_ {
    plan.icons
        .iter()
        .filter_map(move |row| exact_core_plan::icons::icon_of(plan, row).and_then(icon_file))
}

pub(crate) fn icon_file(icon: exact_kernel_style::Icon<'_>) -> Option<String> {
    (icon.path.is_empty() && !icon.svg.is_empty()).then(|| format!("assets/{}", icon.svg))
}

pub(crate) fn fingerprint(digest: &mut Sha256, assets: &Cache, inputs: &BTreeMap<String, Vec<u8>>) {
    for (name, asset) in assets {
        if inputs.contains_key(name) {
            continue;
        }
        digest.update(b"exact-static-asset\0");
        digest.update((name.len() as u64).to_le_bytes());
        digest.update(name);
        digest.update(asset.stamp.len.to_le_bytes());
        digest.update(asset.digest.as_bytes());
    }
}

pub(crate) fn encoded_path(path: &str) -> String {
    url::form_urlencoded::byte_serialize(path.as_bytes())
        .collect::<String>()
        .replace("%2F", "/")
        .replace('+', "%20")
}

/// Collected asset names are relative to the publication, independent of route depth.
pub(crate) fn url(source: &str) -> std::borrow::Cow<'_, str> {
    if let Some((name, suffix)) = local_asset(source) {
        format!("/{name}{suffix}").into()
    } else {
        source.into()
    }
}

/// Resolve an authored image source against the plan's content-hashed asset map (`LLP 1240.006` D1),
/// preserving any `?query` or `#fragment` suffix.
pub(crate) fn url_for<'a>(plan: &Plan, source: &'a str) -> std::borrow::Cow<'a, str> {
    if let Some((name, suffix)) = local_asset(source) {
        if let Some(published) = plan.facts.asset_urls.get(name) {
            let root = crate::embed_build::root(plan);
            return format!("{root}{published}{suffix}").into();
        }
    }
    url(source)
}

#[cfg(test)]
#[path = "assets_tests.rs"]
mod tests;
