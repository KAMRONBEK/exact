use super::*;
use exact_apple_stamp::drag_files::needs_drag_reads;
use exact_core_link::StyleReader;
use sha2::{Digest, Sha256};

pub const EXPRESSION_RECORD: &str = "linked-expressions.json";

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LinkedValues {
    pub bodies: Vec<Vec<u8>>,
    /// Whether the kind list distinguishes native controls that share a node or event.
    #[serde(default)]
    pub native_controls: bool,
    pub styles: Vec<String>,
    /// The names of the style readers that the recording linker knew. Older records omit them.
    #[serde(default)]
    pub readers: Vec<String>,
    /// A fixed evaluator records these beside its bodies. Older records omit the list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kinds: Option<Vec<String>>,
    /// What a build that takes any expression records in place of bodies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub any_expression: Option<AnyExpression>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AnyExpression {
    /// The evaluator's instructions and functions. A later compiler can write one that the
    /// build lacks.
    pub instructions: Vec<String>,
    /// The kinds of element, attribute, event, command and declaration in the build's plan.
    /// Its native code covers no others.
    pub kinds: Vec<String>,
}

impl LinkedValues {
    pub fn collect(
        plan: &exact_plan::Plan,
        images: bool,
        any_expression: bool,
    ) -> std::result::Result<Self, String> {
        let (bodies, any_expression) = if any_expression {
            let open = AnyExpression {
                instructions: exact_core_link::Reach::instructions(plan),
                kinds: exact_core_link::kinds(plan)?,
            };
            (Vec::new(), Some(open))
        } else {
            (linked_bodies(plan, images)?, None)
        };
        let mut styles = std::collections::BTreeSet::new();
        if any_expression.is_some() {
            styles.insert(length_reader_key());
        }
        each_style(plan, |_, key, _| {
            styles.insert(key);
        })?;
        Ok(Self {
            bodies,
            native_controls: true,
            kinds: if any_expression.is_none() {
                Some(exact_core_link::kinds(plan)?)
            } else {
                None
            },
            styles: styles.into_iter().collect(),
            readers: StyleReader::NAMES.iter().map(|&name| name.into()).collect(),
            any_expression,
        })
    }

    pub fn is_sorted(&self) -> bool {
        let open = self.any_expression.as_ref();
        self.bodies.is_sorted()
            && self.styles.is_sorted()
            && self
                .kinds
                .as_ref()
                .is_none_or(|kinds| open.is_none() && kinds.is_sorted())
            && open.is_none_or(|open| open.instructions.is_sorted() && open.kinds.is_sorted())
    }

    /// Whether the build evaluates the expression with this wire body.
    fn evaluates(&self, body: &[u8]) -> bool {
        let Some(AnyExpression { instructions, .. }) = &self.any_expression else {
            return self
                .bodies
                .binary_search_by(|b| b.as_slice().cmp(body))
                .is_ok();
        };
        expression_instructions(body)
            .all(|name| name.is_some_and(|name| instructions.binary_search(&name).is_ok()))
    }

    fn has_style(&self, key: &str, reader: Option<StyleReader>) -> bool {
        // An evaluator that takes any expression links the guard calls.
        (reader == Some(StyleReader::GuardCalls) && self.any_expression.is_some())
            || (self.styles)
                .binary_search_by(|own| own.as_str().cmp(key))
                .is_ok()
    }

    /// Whether the record can tell if the build has this reader.
    fn names(&self, reader: Option<StyleReader>) -> bool {
        reader.is_none_or(|reader| self.readers.iter().any(|name| name == reader.name()))
    }
}

/// The same wire names identify a candidate's instructions on both Apple hosts.
/// An unknown instruction or function cannot qualify for an update.
pub fn expression_instructions(body: &[u8]) -> impl Iterator<Item = Option<String>> + '_ {
    exact_plan::bytecode::instructions(body).map(|step| {
        let step = step.ok()?;
        let call = if step.op == exact_plan::Opcode::Call {
            Some(exact_plan::Stdlib::from_wire(step.args[0] as u8)?)
        } else {
            None
        };
        Some(exact_core_link::instruction(step.op, call))
    })
}

fn length_reader_key() -> String {
    digest(exact_core_plan::update_lengths::READER)
}

fn each_style(
    plan: &exact_plan::Plan,
    mut visit: impl FnMut(exact_plan::BindingsId, String, Option<StyleReader>),
) -> std::result::Result<(), String> {
    exact_core_link::each_uikit_style(plan, &mut |id, key, reader| {
        visit(id, digest(key), reader);
    })
}

/// Only builds with a bootstrap can serve as delivery evidence.
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BuildRecord<L = LinkedValues> {
    pub version: u32,
    pub target: String,
    pub executable_sha256: String,
    pub bootstrap_sha256: Option<String>,
    /// Whether the build opens `app.ibc` of every update. Older records omit it.
    #[serde(default)]
    pub reads_script: bool,
    /// Whether the installed carrier can bind `exact:http`. Older records omit this field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_http: Option<bool>,
    pub links: L,
}

/// What a build record says of the style values and readers that a plan needs.
#[derive(Default)]
pub struct StyleGaps {
    /// The build has no code for these.
    pub missing: Vec<exact_plan::BindingsId>,
    /// The record is from before their readers had names.
    pub unrecorded: Vec<exact_plan::BindingsId>,
}

impl<L> BuildRecord<L> {
    pub fn new(executable: &[u8], bootstrap: Option<&[u8]>, links: L) -> Self {
        let digest = |bytes: &[u8]| format!("{:x}", Sha256::digest(bytes));
        Self {
            version: 2,
            target: "ios-arm64".into(),
            executable_sha256: digest(executable),
            bootstrap_sha256: bootstrap.map(digest),
            reads_script: false,
            app_http: Some(false),
            links,
        }
    }
}

/// Collect the wire keys for a release after UIKit link generation has succeeded.
pub fn linked_bodies(
    plan: &exact_plan::Plan,
    images: bool,
) -> std::result::Result<Vec<Vec<u8>>, String> {
    let usage = exact_core_link::admit_ios_product(
        plan,
        images,
        exact_core_link::IosArchive::Standalone,
        !plan.tools.is_empty(),
        &mut Default::default(),
    )?
    .used;
    let mut bodies = std::collections::BTreeSet::new();
    each_expression(plan, &usage, exact_core_link::DYNAMIC.opcodes, |_, key| {
        bodies.insert(key);
    });
    Ok(bodies.into_iter().map(|key| key.to_vec()).collect())
}

impl BuildRecord {
    /// One binding can lack several alternatives or metric columns.
    pub fn each_missing_style(
        &self,
        plan: &exact_plan::Plan,
        mut missing: impl FnMut(&'static str, u32),
    ) -> std::result::Result<(), String> {
        use exact_core_plan::BindingKey;
        for id in self.style_gaps(plan)?.missing {
            let row = plan.binding(id);
            missing(
                row.style_id().map_or("style", |id| id.name()),
                row.expr.offset,
            );
        }
        Ok(())
    }

    /// Keep the binding identity so a diagnostic can name its element.
    pub fn style_gaps(&self, plan: &exact_plan::Plan) -> std::result::Result<StyleGaps, String> {
        let links = &self.links;
        let lengths = links.has_style(&length_reader_key(), None);
        let mut gaps = std::collections::BTreeMap::new();
        each_style(plan, |id, key, reader| {
            if links.has_style(&key, reader)
                || (reader.is_none()
                    && lengths
                    && exact_core_link::reads_update_length(plan, &plan.binding(id)))
            {
                return;
            }
            // A known missing key wins over an unknown reader on the same binding.
            *gaps.entry(id).or_insert(false) |= links.names(reader);
        })?;
        let mut out = StyleGaps::default();
        for (id, missing) in gaps {
            if missing {
                out.missing.push(id);
            } else {
                out.unrecorded.push(id);
            }
        }
        Ok(out)
    }

    /// The kinds in `plan` that the build has no code for.
    pub fn missing_kinds(
        &self,
        plan: &exact_plan::Plan,
        recovery: Option<&exact_plan::Plan>,
    ) -> std::result::Result<Vec<String>, String> {
        let own = self
            .links
            .any_expression
            .as_ref()
            .map(|open| &open.kinds)
            .or(self.links.kinds.as_ref())
            .ok_or(
                "iOS plan kinds not checked. Rebuild the app to record the controls it links.",
            )?;
        let mut kinds = exact_core_link::kinds(plan)?;
        kinds.retain(|kind| own.binary_search(kind).is_err());
        if !self.links.native_controls && !kinds.is_empty() {
            let recovered: Vec<_> = recovery
                .into_iter()
                .flat_map(exact_core_plan::native_controls)
                .collect();
            kinds.retain(|kind| !recovered.contains(&kind.as_str()));
            if let Some(kind) = exact_core_plan::native_controls(plan)
                .find(|kind| kinds.iter().any(|name| name == kind))
            {
                return Err(format!("iOS plan kinds not checked. The record predates {kind} and the recovery plan does not establish support. Supply the recovery release that uses it or rebuild the app."));
            }
        }
        Ok(kinds)
    }

    /// Count repeated references separately and retain their offsets for diagnostics.
    pub fn each_missing(
        &self,
        plan: &exact_plan::Plan,
        mut missing: impl FnMut(u32),
    ) -> std::result::Result<(), String> {
        use exact_core_plan::AdmissionHost::UIKit;
        let usage = exact_core_link::DYNAMIC
            .admit_on(UIKit, plan, |_, _| {})?
            .used;
        // A candidate must account for every opcode, including ones the build lacks.
        each_expression(
            plan,
            &usage,
            |_| true,
            |offset, key| {
                if !self.links.evaluates(&key) {
                    missing(offset);
                }
            },
        );
        Ok(())
    }
}

fn each_expression<'a>(
    plan: &'a exact_plan::Plan,
    usage: &exact_core_plan::Counts,
    opcodes: fn(&str) -> bool,
    mut visit: impl FnMut(u32, exact_plan::CodeSlice<'a>),
) {
    if exact_core_plan::needs_session(plan, usage, opcodes) {
        plan.each_code(&mut |row| {
            if row.len > 0 {
                visit(row.offset, plan.code_at(row));
            }
        });
    }
}

pub(super) fn record_links(
    product: &Product,
    bootstrap: Option<&[u8]>,
    links: Option<&LinkedValues>,
    hooks: &swift_hooks::SwiftHooks,
) -> Result<()> {
    let path = product.bundle.with_file_name(EXPRESSION_RECORD);
    let Some(links) = links else {
        if path.try_exists()? {
            fs::remove_file(path)?;
        }
        return Ok(());
    };
    let executable = fs::read(&product.executable)?;
    let record = BuildRecord {
        reads_script: hooks.checks_script(),
        app_http: Some(hooks.ibex_http()),
        ..BuildRecord::new(&executable, bootstrap, links)
    };
    let dir = path.parent().unwrap();
    let temp = tempfile::NamedTempFile::new_in(dir)?;
    let mut writer = std::io::BufWriter::new(temp);
    serde_json::to_writer(&mut writer, &record)?;
    let temp = writer.into_inner().map_err(|e| e.to_string())?;
    temp.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}

/// The C declarations of the delivery link unit, kept beside its source.
pub(super) const C_HEADER: &str = include_str!("../../../delivery/include/exact_delivery.h");

/// Validates `app_dir/delivery.json` when present (a build keeps the wall-clock root expiry
/// check that launch omits), appends the delivery header and Swift host source, and returns
/// the canonical JSON bytes to embed in the app bundle. An app without it gets nothing.
pub fn prepare(
    app_dir: &Path,
    header: &mut String,
    sources: &mut Vec<PathBuf>,
    packages: &native_views::local::Packages,
) -> Result<Option<Vec<u8>>> {
    let_or_return!(Some(mut cfg) = read(app_dir)? => Ok(None));
    if let Some(bytes) = &packages.receipt {
        let release: exact_module_schema::local::Release = serde_json::from_slice(bytes)?;
        cfg.linked_capabilities
            .extend(release.delivery_capabilities());
    }
    let bytes = serde_json::to_vec(&cfg).map_err(|e| format!("serialize delivery.json: {e}"))?;
    exact_delivery::DeliveryBootstrap::parse_and_validate(&bytes)
        .map_err(|e| format!("generated delivery.json: {e}"))?;
    header.push_str(C_HEADER);
    sources.push(root().join("apple/delivery/swift/DeliveryHost.swift"));
    Ok(Some(bytes))
}

fn read(app_dir: &Path) -> Result<Option<exact_delivery::DeliveryBootstrap>> {
    let path = contract::delivery_file(app_dir);
    return_if!(!path.is_file() => Ok(None));
    let file = path.display();
    let raw = fs::read(&path)
        .map_err(|e| format!("read {file}: {e}; supply a readable delivery.json"))?;
    let cfg = contract::delivery_bootstrap(app_dir, &raw)
        .map_err(|e| format!("invalid {file}: {e}; fix the signed root or delivery.json fields"))?;
    use exact_module_schema::local::Release;
    reject_if!(cfg
        .linked_capabilities
        .iter()
        .any(|item| item.starts_with(Release::CAPABILITY_PREFIX)) =>
        "delivery.json cannot grant native module capabilities; these come from the linked providers".into());
    reject_if!(cfg.linked_capabilities.iter().any(|item| item.starts_with("host.ios.")) =>
        "delivery.json cannot declare host.ios capabilities; the iOS build records what its plan needs".into());
    Ok(Some(cfg))
}

/// An iOS update needs each widget intent it reads, the drawing code for its vectors, and the
/// installed font table and route settings. A plan names drawings, font stacks and routes by
/// number, so another table can show the wrong shape, font or sheet (LLP 1172.014 E7).
pub fn ios_needs(plan: &exact_plan::Plan) -> std::collections::BTreeSet<String> {
    ios_plan_needs(plan, images::page_pictures(plan).needed())
}

fn ios_plan_needs(plan: &exact_plan::Plan, pictures: bool) -> std::collections::BTreeSet<String> {
    let vectors = exact_apple_stamp::vectors::needed(plan);
    let vectors = vectors.then(|| exact_delivery::IOS_VECTORS.to_owned());
    let fonts = exact_apple_stamp::plist::serialize_custom_font_stacks(plan);
    let fonts = fonts.map(|table| format!("host.ios.v1.{}", font_table(&table)));
    let vectors = vectors.into_iter().chain(vector_parts(plan));
    let placed = plan
        .resources
        .iter()
        .filter(|row| plan.str(row.source) == exact_plan::PLACED_WIDGETS)
        .filter_map(|row| exact_core_plan::host_facts::literal_target(plan, row))
        .map(|kind| format!("{PLACED_KIND}{kind}"));
    let routes = route_settings(plan);
    let screen = selection::screen_turn(plan).then(|| SCREEN_TURN.to_owned());
    let models = exact_plan_analysis::arguments::model_call(plan, "ios", |_, _| Ok(()));
    let controls = exact_core_plan::native_controls(plan).map(|kind| match kind {
        "handlers.swipe-toggle" => SWIPE_TOGGLES.to_owned(),
        _ => format!("{CONTROL}{kind}"),
    });
    vectors
        .chain(fonts)
        .chain(placed)
        .chain(routes)
        .chain(exact_core_plan::confirms_leave(plan).then(|| CONFIRM_LEAVE.into()))
        .chain(selection::glass_availability(plan).then(|| GLASS_AVAILABILITY.to_owned()))
        .chain(pictures.then(|| PICTURES.into()))
        .chain(selection::button_symbols(plan).then(|| BUTTON_SYMBOLS.into()))
        .chain(selection::menu_pictures(plan).then(|| MENU_PICTURES.into()))
        .chain(screen)
        .chain((models != Ok(None)).then(|| WORLD_MODELS.into()))
        .chain(controls)
        .chain(
            exact_apple_stamp::classify::unlinked_template(plan).map(|_| SHARE_TEMPLATE.to_owned()),
        )
        .chain(selection::share_files_required(plan, "ios").then(|| SHARE_FILES.to_owned()))
        .chain(exact_core_plan::host_facts::reads_frames(plan).then(|| FRAME_COUNTS.into()))
        .chain(exact_core_plan::show_file_required(plan).then(|| SHOW_FILE.to_owned()))
        .chain(
            exact_core_plan::host_facts::reads_delivery_refusal(plan)
                .then(|| DELIVERY_REFUSALS.into()),
        )
        .collect()
}

fn route_settings(plan: &exact_plan::Plan) -> Option<String> {
    let settings = swift_hooks::window_hooks::numbered_settings(plan);
    table_name(exact_delivery::IOS_ROUTES, &settings)
}

/// The name of a table that a build compiles into the app, or nothing for an empty one.
pub fn table_name(prefix: &str, table: &str) -> Option<String> {
    (!table.is_empty()).then(|| format!("{prefix}{}", digest(table)))
}

pub(super) fn digest(bytes: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// The parts of the drawing code that an app links only for its own drawings. Without one of them
/// it cannot read a drawing that uses it.
fn vector_parts(plan: &exact_plan::Plan) -> impl Iterator<Item = String> {
    use exact_kernel_style::style::roles::role_of;
    use exact_schema::NodeType::{SvgClipPath, SvgLinearGradient, SvgMask, SvgRadialGradient};
    let has = |kinds: [exact_schema::NodeType; 2]| {
        let mut nodes = plan.nodes.iter();
        nodes.any(|n| kinds.iter().any(|&kind| n.node_type == kind as u8))
    };
    let parts = [
        ("clips", has([SvgClipPath, SvgMask])),
        ("gradients", has([SvgLinearGradient, SvgRadialGradient])),
        ("moving", exact_vector::uikit_moves(plan)),
        (
            "loops",
            exact_vector::has_loops(plan, exact_vector::Catalogue::Uikit),
        ),
    ];
    let parts = parts.into_iter().filter(|(_, used)| *used);
    let colours = crate::build::system_colours::vectors(plan).into_iter();
    let colours = colours.filter_map(|role| Some(format!("color:{}", role_of(role - 1)?.name)));
    let names = parts.map(|(name, _)| name.to_owned()).chain(colours);
    names.map(|name| format!("{}-{name}", exact_delivery::IOS_VECTORS))
}

/// An update cannot bring a font file, so its table has to be the installed one.
pub fn font_table(table: &[u8]) -> String {
    format!("file:font-stacks.json#{:x}", Sha256::digest(table))
}

const PICTURES: &str = "host.ios.v1.pictures";
const BUTTON_SYMBOLS: &str = "host.ios.v1.button_symbols";
const MENU_PICTURES: &str = "host.ios.v1.menu_pictures";
const SHARE_TEMPLATE: &str = "host.ios.v1.share_template";
const SHARE_FILES: &str = "host.ios.v1.share_files";
const SHOW_FILE: &str = "host.ios.v1.show_file";
const SHARE_READS: &str = "file:ExactShareReads.json#";
const DRAG_READS: &str = "file:ExactDragReads.json#";

fn file_grants(
    caps: &mut std::collections::BTreeSet<String>,
    host: &str,
    bundle: &Path,
    plan: &exact_plan::Plan,
) -> Result<()> {
    if needs_drag_reads(plan) {
        let table = fs::read(bundle.join("ExactDragReads.json"))?;
        caps.insert(format!("{host}.{DRAG_READS}{}", digest(table)));
    }
    let share = bundle.join("ExactShareReads.json");
    if share.try_exists()? {
        caps.insert(format!("{host}.{SHARE_READS}{}", digest(fs::read(share)?)));
    }
    Ok(())
}

const CONTROL: &str = "host.ios.v1.control:";
const SECRET_STORE: &str = "host.ios.v1.exact:secrets";
const GLASS_AVAILABILITY: &str = "host.ios.v1.glass_availability";
const SCREEN_TURN: &str = "host.ios.v1.screen_turn";
const CONFIRM_LEAVE: &str = "host.ios.v1.confirm_leave";
const DELIVERY_REFUSALS: &str = "host.ios.v1.delivery-refusals";
const SWIPE_TOGGLES: &str = "host.ios.v1.swipe_toggles";
const WORLD_MODELS: &str = "host.ios.v1.world_models";
const FRAME_COUNTS: &str = "host.ios.v1.frame_counts";
const PLACED_KIND: &str = "host.ios.v1.placed:";

#[allow(clippy::too_many_arguments)]
pub(super) fn prepare_ios(
    paths: (&Path, &Path),
    app: (&exact_plan::Plan, &contract::Manifest),
    packages: &native_views::local::Packages,
    flags: (bool, bool),
    out: (&mut String, &mut Vec<PathBuf>),
) -> Result<Option<Vec<u8>>> {
    let (bundle, app_dir) = paths;
    let (plan, manifest) = app;
    let (secrets, app_code) = flags;
    let bootstrap = prepare(app_dir, out.0, out.1, packages)?;
    record_ios_needs(
        bundle, bootstrap, plan, app_dir, manifest, secrets, app_code,
    )
}

pub(super) fn record_ios_needs(
    bundle: &Path,
    bootstrap: Option<Vec<u8>>,
    plan: &exact_plan::Plan,
    app_dir: &Path,
    manifest: &contract::Manifest,
    secrets: bool,
    app_code: bool,
) -> Result<Option<Vec<u8>>> {
    let_or_return!(Some(bytes) = bootstrap => Ok(None));
    let mut cfg: exact_delivery::DeliveryBootstrap = serde_json::from_slice(&bytes)?;
    cfg.linked_capabilities
        .extend(source_needs(app_dir, manifest, plan, app_code)?);
    if secrets {
        cfg.linked_capabilities.insert(SECRET_STORE.into());
    }
    file_grants(&mut cfg.linked_capabilities, "host.ios.v1", bundle, plan)?;
    let bytes = serde_json::to_vec(&cfg)?;
    exact_delivery::DeliveryBootstrap::parse_and_validate(&bytes)
        .map_err(|e| format!("generated delivery.json: {e}"))?;
    Ok(Some(bytes))
}

/// Recreate the plan requirements and fixed tables that a standalone build records.
pub fn ios_source_needs(
    app_dir: &Path,
    plan: &exact_plan::Plan,
) -> Result<std::collections::BTreeSet<String>> {
    let manifest = contract::Manifest::read(app_dir)
        .map_err(Failure::check)?
        .for_ios();
    source_needs(
        app_dir,
        &manifest,
        plan,
        super::app_code::uses_any(app_dir, plan),
    )
}

fn source_needs(
    app_dir: &Path,
    manifest: &contract::Manifest,
    plan: &exact_plan::Plan,
    app_code: bool,
) -> Result<std::collections::BTreeSet<String>> {
    let mut needs = ios_needs(plan);
    if app_code {
        let digest = super::app_code::delivery_digest(app_dir, plan, &manifest.json)
            .map_err(Failure::check)?;
        needs.extend(digest.map(|value| format!("{}{value}", exact_delivery::IOS_APP_CODE)));
    }
    let worlds = publication::worlds(&manifest.json)?;
    let shown = super::default_world(&worlds);
    needs.extend(shown.and_then(|first| world_table_name(exact_delivery::IOS_WORLDS, plan, first)));
    needs.extend(super::widgets::declared::digests(app_dir, manifest, plan)?);
    Ok(needs)
}

/// The signed manifest must name the store so that the installed app can check its links
/// before loading the code. A publisher can omit this name even from a valid manifest.
/// `linked` is the plan of a release that brought no `app.ibc`. The code in that app, such as the
/// Rust crate of `rust.module.package`, answers the sources that this plan calls.
pub fn check_ios_bytecode(
    manifest: &exact_delivery::BundleManifest,
    plan: Option<&exact_plan::Plan>,
    bytes: Option<&[u8]>,
    linked: Option<&exact_plan::Plan>,
) -> std::result::Result<(), String> {
    // Only the installed app knows which sources its compiled code answers.
    let script_plan = plan.filter(|_| {
        !manifest
            .linked_capabilities
            .iter()
            .any(|key| key.starts_with(exact_delivery::IOS_APP_CODE))
    });
    let Some(bytes) = bytes else {
        let answered: Vec<_> = linked
            .into_iter()
            .flat_map(exact_core_plan::app_source_names)
            .collect();
        if let Some(name) = script_plan
            .into_iter()
            .flat_map(exact_core_plan::app_source_names)
            .find(|name| !answered.contains(name))
        {
            return Err(format!(
                "The update plan calls `{name}` but the manifest omits app.ibc. Compile app.ts with the plan and include app.ibc in the update."
            ));
        }
        return Ok(());
    };
    let grants = exact_js_ibex::secret_grants(bytes)
        .map_err(|e| format!("Cannot verify app.ibc ({e:?}). Recompile the app's TypeScript."))?;
    if !grants.is_empty() && !manifest.linked_capabilities.contains(SECRET_STORE) {
        return Err(format!("app.ibc needs exact:secrets. Ship a binary with the Keychain store and copy {SECRET_STORE} from its delivery.json into the update."));
    }
    if let Some(plan) = script_plan {
        use exact_js_ibex::IbexAppCarrier;
        // With a pinned build the record check has already admitted the HTTP grant.
        let loaded = match (
            super::app_http(Some(bytes)),
            manifest.linked_capabilities.contains(SECRET_STORE),
        ) {
            (true, true) => IbexAppCarrier::verify_sending_and_keeping(plan, bytes, &[]),
            (true, false) => IbexAppCarrier::verify_sending(plan, bytes, &[]),
            (false, true) => IbexAppCarrier::verify_keeping(plan, bytes, &[]),
            (false, false) => IbexAppCarrier::verify_plan_exports(plan, bytes),
        };
        loaded.map_err(|why| {
            format!(
                "Cannot load app.ibc for the update plan. {why}. Recompile app.ts with the plan."
            )
        })?;
    }
    Ok(())
}

/// Refuses an iOS update that brings another plan's drawings, or that leaves out what its plan
/// needs. It may leave a name out, for an app from before these names, if its drawings, fonts and
/// route settings have the numbers of `prior`, the release inside that app.
pub fn check_prepared_ios_update(
    prior: Option<&exact_plan::Plan>,
    plan: &exact_plan::Plan,
    manifest: &exact_delivery::BundleManifest,
    prefix: &exact_delivery::prepare::AssetPrefix<'_>,
) -> std::result::Result<(), String> {
    use exact_apple_stamp::vectors::bake;
    use exact_delivery::{IOS_ROUTES, IOS_VECTORS, IOS_WORLDS, VECTORS};
    const COPY: &str = "Copy linked_capabilities from delivery.json and the assets from delivery-assets.json, both in the app that the candidate was built as.";
    let needs = ios_plan_needs(plan, false);
    let listed = &manifest.linked_capabilities;
    if !plan.declared_defaults().is_empty()
        && prior.is_some_and(|plan| plan.declared_defaults().is_empty())
    {
        return Err("The first field default needs a new iOS build with the field-default reader. Ship that build before this update.".into());
    }
    if !listed.contains(PICTURES) {
        if let Some(name) = images::page_pictures(plan).supplied(manifest, prefix)? {
            return Err(format!("The update brings {name} without listing {PICTURES}. Ship an iOS build with the release picture reader. {COPY}"));
        }
    }
    if needs.contains(WORLD_MODELS) && !listed.contains(WORLD_MODELS) {
        return Err(format!("The update uses loadModel or unloadModel. Ship a binary with game model support. {COPY}"));
    }
    if needs.contains(CONFIRM_LEAVE) && !listed.contains(CONFIRM_LEAVE) {
        return Err(format!(
            "The update uses `-exact-confirm-leave`. Ship a binary with the departure prompt. {COPY}"
        ));
    }
    let has_table = |prefix: &str| {
        listed.iter().any(|name| {
            name.strip_prefix("host.ios.v1.")
                .is_some_and(|file| file.starts_with(prefix))
        })
    };
    if needs.contains(MENU_PICTURES) && !listed.contains(MENU_PICTURES) {
        return Err(format!(
            "The update uses bundled menu pictures. Ship a binary with the menu picture reader. {COPY}"
        ));
    }
    if needs.contains(SHARE_TEMPLATE) && !listed.contains(SHARE_TEMPLATE) {
        return Err(format!(
            "The update uses a share `template`. Ship a binary with the template renderer. {COPY}"
        ));
    }
    if needs.contains(SHARE_FILES) {
        if !listed.contains(SHARE_FILES) {
            return Err(format!("The update uses `share(files=...)` without listing file sharing. Ship a binary with file sharing. {COPY}"));
        }
        if !has_table(SHARE_READS) && sharing::shares_files(plan, "ios", false) {
            return Err(format!("The update uses `share(files=...)` but lists no digest for ExactShareReads.json. Grant read access in the binary or guard the share with `canShareFiles`. {COPY}"));
        }
    }
    if needs.contains(SHOW_FILE) {
        if !listed.contains(SHOW_FILE) {
            return Err(format!("The update uses `showFile` without listing Quick Look. Ship a binary with `showFile`. {COPY}"));
        }
        if !has_table(SHARE_READS) {
            return Err(format!(
                "The update uses `showFile` but lists no digest for ExactShareReads.json. {COPY}"
            ));
        }
    }
    if needs_drag_reads(plan) && !has_table(DRAG_READS) {
        return Err(format!("The update needs the installed app’s readable folders for file drags but lists no digest for ExactDragReads.json. {COPY}"));
    }
    let vectors = needs
        .contains(IOS_VECTORS)
        .then(|| bake(plan))
        .transpose()?;
    if let Some(vectors) = &vectors {
        let own = match manifest.assets.get(VECTORS) {
            Some(brought) => *brought == blob(vectors),
            None => !listed.contains(IOS_VECTORS),
        };
        if !own {
            return Err(format!(
                "The update brings no {VECTORS} of its own plan. {COPY}"
            ));
        }
    }
    // An installed app with settings keeps them also for a plan without any.
    let settings = route_settings(plan);
    let mut names = listed.iter().filter(|name| name.starts_with(IOS_ROUTES));
    if let Some(name) = names.clone().find(|name| Some(*name) != settings.as_ref()) {
        return Err(format!(
            "The update lists {name}, the route settings of another plan. {COPY}"
        ));
    }
    if names.next().is_none() && prior.and_then(route_settings) != settings {
        return Err(format!("The update has other route settings than the recovery release and does not list them. An installed app would give a route the split widths or sheet of another one. Ship a new binary. {COPY}"));
    }
    // Only the app.json tells a world from a canvas that the app draws, so a missing name passes.
    let canvases = super::world::canvas_digest(plan);
    let own = |name: &str| name.rsplit('#').next() == canvases.as_deref();
    let mut worlds = listed.iter().filter(|name| name.starts_with(IOS_WORLDS));
    if let Some(name) = worlds.find(|name| !own(name)) {
        return Err(format!(
            "The update lists {name}, the canvas worlds of another plan. {COPY}"
        ));
    }
    let kept = |name: &str| {
        prior.is_some_and(|prior| match name == IOS_VECTORS {
            true => bake(prior).ok() == vectors,
            false => ios_needs(prior).contains(name),
        })
    };
    let mut missing = needs.difference(listed);
    match missing.find(|name| !kept(name)) {
        Some(name) if name.starts_with(CONTROL) => Err(format!(
            "plan.kind-unlinked: {} needs a native control absent from the recovery release. Ship a new binary. {COPY}", &name[CONTROL.len()..]
        )),
        Some(name) if name == BUTTON_SYMBOLS => Err(format!(
            "The update puts an image or a `progress` spinner inside a button. Ship a binary with the button symbol reader. {COPY}"
        )),
        Some(name) if name == GLASS_AVAILABILITY => Err(format!(
            "The update reads liquidGlassAvailable. Ship a binary that reads this field from exactViewport(). {COPY}"
        )),
        Some(name) if name == SCREEN_TURN => Err(format!(
            "The update reads orientationType or orientationAngle. Ship a binary that reads either field from exactViewport(). {COPY}"
        )),
        Some(name) if name == DELIVERY_REFUSALS => Err(format!(
            "The update reads refusedReason or refusedSeq but does not list {name}. Ship a binary with the update refusal reader. {COPY}"
        )),
        Some(name) if name == SWIPE_TOGGLES => Err(format!(
            "The update needs handlers.swipe-toggle to report row gestures. Ship a binary with swipe reporting. {COPY}"
        )),
        Some(name) if name == FRAME_COUNTS => Err(format!(
            "The update reads exactFrames(). Ship a binary that links the window counter. {COPY}"
        )),
        Some(name) if name.starts_with(PLACED_KIND) => Err(format!(
            "The update reads a widget without listing {name}. {COPY}"
        )),
        Some(name) => Err(format!("The update lists no {name}, and the recovery release has other drawings or fonts under the same numbers. An installed app that keeps its own would show the wrong ones. {COPY}")),
        None => Ok(()),
    }
}

/// Records the Mac host features a build linked in its bundled `delivery.json`, bound to the
/// `plan.bin` and `vectors.bin` it ships. The installed app and the signer refuse an update
/// whose list names a feature the installed executable lacks (LLP 1172.014 E2).
pub fn record_mac_host<'a>(
    bootstrap: &[u8],
    linked: impl IntoIterator<Item = &'a str>,
    bundle: &Path,
    (source, plan): (&exact_plan::Plan, &[u8]),
    vectors: &[u8],
) -> Result<Vec<u8>> {
    use exact_delivery::{DeliveryBootstrap, FEATURE_HOSTS, MAC_HOST, VECTORS};
    let mut cfg: DeliveryBootstrap = serde_json::from_slice(bootstrap)?;
    let caps = &mut cfg.linked_capabilities;
    if caps.iter().any(|cap| cap.starts_with("host.macos.")) {
        return Err("delivery.json cannot declare host.macos capabilities; the Mac build records the features it links".into());
    }
    caps.insert(MAC_HOST.into());
    file_grants(caps, MAC_HOST, bundle, source)?;
    caps.extend(linked.into_iter().map(|name| format!("{MAC_HOST}.{name}")));
    let [host, _] = &FEATURE_HOSTS;
    let files = [(host.asset, plan), (VECTORS, vectors)];
    caps.extend(
        host.plan_files(
            &files
                .map(|(name, bytes)| (name.to_owned(), blob(bytes)))
                .into(),
        ),
    );
    let bytes = serde_json::to_vec(&cfg).map_err(|e| format!("serialize delivery.json: {e}"))?;
    DeliveryBootstrap::parse_and_validate(&bytes)
        .map_err(|e| format!("generated delivery.json: {e}"))?;
    Ok(bytes)
}

pub(crate) fn check_ios(
    plan: &exact_plan::Plan,
    linked: impl FnOnce() -> Result<bool>,
) -> Option<(&'static str, String)> {
    let (key, missing) = exact_apple_stamp::classify::unlinked_delivery(plan)?;
    check_request(plan, key, missing, linked)
}

pub fn check_mac(
    plan: &exact_plan::Plan,
    app_dir: &Path,
    standalone: bool,
) -> Option<(&'static str, String)> {
    let (key, missing) = if exact_core_plan::calls_command(plan, exact_core_plan::MAC_RELAUNCH) {
        ("command.relaunch", "To use relaunch() on macOS, add a signed delivery.json beside app.contract and build a standalone app.")
    } else {
        (exact_core_plan::delivery_check_key(plan)?, "To use deliveryCheck() or checkStatus on macOS, add a signed delivery.json beside app.contract and build a standalone app.")
    };
    check_request(plan, key, missing, || {
        if standalone {
            configured(app_dir)
        } else {
            Ok(false)
        }
    })
}

fn check_request(
    plan: &exact_plan::Plan,
    key: &'static str,
    missing: &str,
    linked: impl FnOnce() -> Result<bool>,
) -> Option<(&'static str, String)> {
    if exact_core_plan::any_command(plan, |name, n| {
        name == exact_core_plan::DELIVERY_CHECK && n != 0
    }) {
        return Some((
            exact_core_plan::DELIVERY_CHECK_KEY,
            "Call deliveryCheck() without arguments. The installed delivery.json supplies the origin.".into(),
        ));
    }
    match linked() {
        Ok(true) => None,
        Ok(false) => Some((key, missing.into())),
        Err(error) => Some((key, error.to_string())),
    }
}

pub(crate) fn configured(app_dir: &Path) -> Result<bool> {
    read(app_dir).map(|cfg| cfg.is_some())
}

impl CoreArchivePlan {
    pub fn link_checks(&self, prefix: &str, header: &mut String, swift: &mut String) {
        use std::fmt::Write;
        let status = if self.update_refusals {
            header.push_str("typedef struct { uint64_t sequence; uint8_t code; uint8_t reason[12]; } ExactDeliveryStatus;\n");
            "ExactDeliveryStatus"
        } else {
            "uint8_t"
        };
        let _ = write!(
            header,
            "bool {prefix}take_delivery_check(void *);\nbool {prefix}delivery_checked(void *, {status}, uint64_t, bool);\n"
        );
        let _ = write!(
            swift,
            "let takeDeliveryCheck = {prefix}take_delivery_check\nlet deliveryChecked = {prefix}delivery_checked\nextension DeliveryHost.CheckStatus {{ var code: UInt8 {{ switch self {{\n"
        );
        for (code, name) in exact_core_plan::host_facts::DELIVERY_CHECK_STATES
            .iter()
            .enumerate()
        {
            let _ = writeln!(swift, "case .{name}: return {code}");
        }
        swift.push_str("} } }\n");
        swift.push_str(include_str!("../../../delivery/swift/Checks.swift"));
    }
}

/// The delivery hooks a build's `Links.swift` carries: none without `delivery.json`, the
/// session view's, or with them an origin product's start (not its probes), whose scene is
/// the account origin's for an account product.
pub(super) fn hooks(
    json: &Option<Vec<u8>>,
    origin: &Option<origin::Origin>,
    probe: Option<origin_product::Probe<'_>>,
) -> swift_hooks::DeliveryHooks {
    match (json, origin, probe) {
        (None, _, _) => swift_hooks::DeliveryHooks::None,
        (Some(_), Some(origin), None) if origin.account.is_some() => {
            swift_hooks::DeliveryHooks::Account {
                script: origin.account_sources,
            }
        }
        (Some(_), Some(_), None) => swift_hooks::DeliveryHooks::Origin,
        (Some(_), _, _) => swift_hooks::DeliveryHooks::View,
    }
}

/// Stages `hello.plan`, optional `app.ibc`, and delivery metadata (`delivery.json` +
/// `delivery-assets.json`) into `bundle` in one place.
pub(super) fn stage_bundle_assets(
    bundle: &Path,
    canonical: Option<&[u8]>,
    origin: Option<&origin::Origin>,
    plan: &[u8],
    ibc: Option<&[u8]>,
    launches: bool,
) -> Result<()> {
    // Without this file the app reads its launch requests from the plan, where the loader
    // leaves out a declared stream.
    let exls = (launches.then(|| exact_loader::exls::encode_for_plan(plan))).flatten();
    write_bundle(bundle, canonical, origin, plan, ibc, exls.as_deref())?;
    fs::write(bundle.join("hello.plan"), plan)?;
    for (name, bytes) in [("launch.exls", exls.as_deref()), ("app.ibc", ibc)] {
        let path = bundle.join(name);
        if let Some(bytes) = bytes {
            fs::write(&path, bytes)?;
        } else if let Err(error) = fs::remove_file(&path) {
            reject_if!(error.kind() != std::io::ErrorKind::NotFound =>
                "could not remove stale {name} ({error})");
        }
    }
    Ok(())
}

fn blob(bytes: &[u8]) -> exact_delivery::Blob {
    exact_delivery::Blob {
        sha256: Sha256::digest(bytes).into(),
        bytes: bytes.len() as u64,
    }
}

/// The catalogue of a plan that draws nothing.
pub const NO_VECTORS: [u8; 4] = [0; 4];

/// Writes `delivery.json` and the digests of the assets the app launches from
/// (`delivery-assets.json`): `hello.plan` (or an origin product's `origin.plan`), the
/// `vectors.bin` in `bundle`, plus `app.ibc` when the app bundles an `ibex3` carrier and
/// `launch.exls` when the plan has launch rows. The numbers of a plan point into these files, so
/// a release brings its own.
pub(super) fn write_bundle(
    bundle: &Path,
    canonical: Option<&[u8]>,
    origin: Option<&origin::Origin>,
    plan: &[u8],
    ibc: Option<&[u8]>,
    exls: Option<&[u8]>,
) -> Result<()> {
    let (name, plan, exls) = match origin {
        Some(origin) => (origin_product::RESOURCE, origin.envelope.as_slice(), None),
        None => ("hello.plan", plan, exls),
    };
    record(bundle, canonical, name, plan, ibc, exls)
}

pub fn record(
    bundle: &Path,
    canonical: Option<&[u8]>,
    name: &str,
    plan: &[u8],
    ibc: Option<&[u8]>,
    exls: Option<&[u8]>,
) -> Result<()> {
    let_or_return!(Some(canonical) = canonical => Ok(()));
    fs::write(bundle.join("delivery.json"), canonical)?;
    let vectors = bundle.join(exact_delivery::VECTORS);
    if !vectors.try_exists()? {
        fs::write(&vectors, NO_VECTORS)?;
    }
    let vectors = blob(&fs::read(&vectors)?);
    let mut map = BTreeMap::from([(name, blob(plan)), (exact_delivery::VECTORS, vectors)]);
    for (name, bytes) in [("app.ibc", ibc), ("launch.exls", exls)] {
        if let Some(bytes) = bytes {
            map.insert(name, blob(bytes));
        }
    }
    let assets =
        serde_json::to_vec(&map).map_err(|e| format!("serialize delivery-assets.json: {e}"))?;
    fs::write(bundle.join("delivery-assets.json"), assets).map_err(Into::into)
}

/// Appends the delivery link unit beside the archive the app already selected, so delivery
/// adds only its own code and replaces nothing the app links (P9).
pub(super) fn link(
    args: &mut Vec<String>,
    hooks: Option<&swift_hooks::SwiftHooks>,
    simulator: bool,
    refusals: bool,
) -> Result<()> {
    if let Some(hooks) = hooks {
        let (cargo, flags) = archive_variant(
            catalogue::target(simulator),
            "delivery",
            None,
            false,
            Stage::of(hooks, refusals),
        )?;
        let archive = core_product::run_archive(cargo, &flags, "exact_apple_delivery")?;
        args.push(archive.display().to_string());
    }
    Ok(())
}

/// Build the same delivery runtime on a non-UIKit Apple target.
pub fn target_archive(plan: &CoreArchivePlan, script: bool, vectors: bool) -> Result<PathBuf> {
    let (cargo, flags) = archive_variant(
        &plan.target,
        "delivery",
        None,
        plan.development,
        Stage {
            refusals: plan.update_refusals,
            origin: false,
            script,
            vectors,
        },
    )?;
    core_product::run_archive(cargo, &flags, "exact_apple_delivery")
}

#[derive(Clone, Copy)]
pub(super) struct AccountArchive<'a> {
    pub app_modules: bool,
    pub native_measure: bool,
    pub uniform: bool,
    pub opening_display: bool,
    pub app_socket: bool,
    pub app_code: bool,
    pub app_http: bool,
    pub picture_cache: bool,
    pub app_services: exact_library_build::ServicesNeed,
    pub restoration_state: bool,
    pub catalogue: &'a str,
    pub archive: crate::selection::OriginArchive,
    pub origin: &'a origin::Origin,
    pub update_script: bool,
    pub button_hints: bool,
    pub pointer_titles: bool,
    pub access_options: bool,
    pub list_rotors: bool,
    pub combobox: bool,
    pub glass_unions: bool,
    pub window_rotors: bool,
    pub route_motion: bool,
    pub accessibility_actions: bool,
    pub access_focus: bool,
    pub focus_pairs: bool,
    pub control_events: bool,
    pub access_disabled: bool,
    pub link_moves: bool,
    pub drag_results: bool,
    pub choice_keys: bool,
    pub press_detail: bool,
    pub hover_pointer: bool,
    pub pointer_events: bool,
    pub pointer_samples: bool,
    pub touch_facts: bool,
    pub context_events: bool,
    pub apple_backdrop: bool,
    pub backdrop_colour: bool,
    pub platform_paint: bool,
    pub popover_side: bool,
    pub popover_anchor: bool,
    pub popover_rect: bool,
    pub box_transforms: bool,
    pub list_transitions: bool,
    pub background_layers: bool,
    pub live_options: bool,
    pub search_tokens: bool,
}

/// Builds the opt-in link unit `exact-apple-<unit>` (`delivery`, `auth` or `account-origin`)
/// as a static archive for `target` with the device recipe, through its wrapper snapshot like
/// every device archive. An hourly row builds it in the compiler directory it owns.
pub(super) fn build_archive(
    target: &str,
    unit: &str,
    account: Option<AccountArchive<'_>>,
    development: bool,
) -> Result<PathBuf> {
    let (cargo, args) = archive_command(target, unit, account, development)?;
    let library = format!("exact_apple_{}", unit.replace('-', "_"));
    core_product::run_archive(cargo, &args, &library)
        .map_err(|e| format!("exact-apple-{unit} build failed for {target}: {e}").into())
}

pub(super) fn archive_command(
    target: &str,
    unit: &str,
    account: Option<AccountArchive<'_>>,
    development: bool,
) -> Result<(std::process::Command, Vec<String>)> {
    archive_variant(target, unit, account, development, Stage::default())
}

#[derive(Default)]
struct Stage {
    refusals: bool,
    /// The app opens `origin.plan`.
    origin: bool,
    script: bool,
    vectors: bool,
}

impl Stage {
    fn of(hooks: &swift_hooks::SwiftHooks, refusals: bool) -> Self {
        Self {
            refusals,
            origin: hooks.delivery != swift_hooks::DeliveryHooks::View,
            script: hooks.checks_script(),
            vectors: hooks.vectors,
        }
    }
}

fn archive_variant(
    target: &str,
    unit: &str,
    account: Option<AccountArchive<'_>>,
    development: bool,
    stage: Stage,
) -> Result<(std::process::Command, Vec<String>)> {
    let root = root();
    let package = format!("exact-apple-{unit}");
    let kept = unit == "development" || account.is_some_and(|a| a.archive.kept_mutations);
    let http = account.is_some_and(|a| a.app_code && a.app_http);
    let update_http = account.is_some_and(|a| a.update_script && a.origin.actor_http);
    let suffix: String = selected([
        (development, "-development"),
        (kept, "-kept"),
        (
            stage.refusals || account.is_some_and(|a| a.archive.update_refusals),
            "-refusals",
        ),
        (stage.script, "-script"),
        (stage.origin, "-origin"),
        (stage.vectors, "-vectors"),
        (account.is_some_and(|a| a.app_modules), "-app-modules"),
        (account.is_some_and(|a| a.update_script), "-update-script"),
        (update_http, "-update-http"),
        (account.is_some_and(|a| a.link_moves), "-link-moves"),
        (account.is_some_and(|a| a.drag_results), "-drag-results"),
        (account.is_some_and(|a| a.press_detail), "-press-detail"),
        (account.is_some_and(|a| a.choice_keys), "-choices"),
        (account.is_some_and(|a| a.hover_pointer), "-hover-pointer"),
        (account.is_some_and(|a| a.pointer_events), "-pointer"),
        (account.is_some_and(|a| a.pointer_samples), "-samples"),
        (account.is_some_and(|a| a.touch_facts), "-touch-facts"),
        (account.is_some_and(|a| a.context_events), "-context"),
        (account.is_some_and(|a| a.pointer_titles), "-titles"),
        (account.is_some_and(|a| a.access_focus), "-access-focus"),
        (account.is_some_and(|a| a.focus_pairs), "-focus-pairs"),
        (account.is_some_and(|a| a.control_events), "-control-events"),
        (account.is_some_and(|a| a.list_rotors), "-list-rotors"),
        (account.is_some_and(|a| a.combobox), "-combobox"),
        (account.is_some_and(|a| a.glass_unions), "-glass-unions"),
        (account.is_some_and(|a| a.window_rotors), "-window-rotors"),
        (account.is_some_and(|a| a.opening_display), "-display"),
        (account.is_some_and(|a| a.route_motion), "-route-motion"),
        (
            account.is_some_and(|a| a.access_disabled),
            "-access-disabled",
        ),
        (
            account.is_some_and(|a| a.accessibility_actions),
            "-access-actions",
        ),
        (account.is_some_and(|a| a.apple_backdrop), "-apple-backdrop"),
        (
            account.is_some_and(|a| a.backdrop_colour),
            "-backdrop-colour",
        ),
        (account.is_some_and(|a| a.platform_paint), "-platform-paint"),
        (
            account.is_some_and(|a| a.origin.account_modal_panels),
            "-modal-panels",
        ),
        (account.is_some_and(|a| a.popover_side), "-popover-side"),
        (account.is_some_and(|a| a.popover_anchor), "-popover-anchor"),
        (account.is_some_and(|a| a.popover_rect), "-popover-rect"),
        (account.is_some_and(|a| a.search_tokens), "-tokens"),
        (account.is_some_and(|a| a.box_transforms), "-box-transforms"),
        (
            account.is_some_and(|a| a.list_transitions),
            "-list-transitions",
        ),
        (
            account.is_some_and(|a| a.background_layers),
            "-background-layers",
        ),
        (
            account.is_some_and(|a| a.archive.root_settings),
            "-settings",
        ),
        (account.is_some_and(|a| a.picture_cache), "-pictures"),
        (account.is_some_and(|a| a.restoration_state), "-restore"),
        (account.is_some_and(|a| a.archive.wall_clock), "-clock"),
        (account.is_some_and(|a| a.archive.page), "-page"),
        (
            account.is_some_and(|a| a.archive.frame_counts),
            "-frame-counts",
        ),
        (
            account.is_some_and(|a| a.origin.account_secrets),
            "-secrets",
        ),
        (
            account.is_some_and(|a| a.archive.conditional_pan),
            "-conditional-pan",
        ),
        (
            account.is_some_and(|a| a.archive.slider_limits),
            "-slider-limits",
        ),
        (
            account.is_some_and(|a| a.archive.keyboard_context),
            "-keyboard-context",
        ),
        (
            account.is_some_and(|a| a.archive.suggestions),
            "-suggestions",
        ),
        (account.is_some_and(|a| a.archive.localized), "-localized"),
        (
            account.is_some_and(|a| a.archive.shared_labels),
            "-shared-labels",
        ),
        (
            account.is_some_and(|a| a.archive.text_line_ink),
            "-line-ink",
        ),
        (account.is_some_and(|a| a.archive.inset_clip), "-inset-clip"),
        (account.is_some_and(|a| a.archive.box_edges), "-box-edges"),
        (account.is_some_and(|a| a.archive.image_fade), "-image-fade"),
        (
            account.is_some_and(|a| a.archive.scroll_clip),
            "-scroll-clip",
        ),
        (account.is_some_and(|a| a.archive.hover_look), "-hover-look"),
        (account.is_some_and(|a| a.archive.focus_look), "-focus-look"),
        (
            account.is_some_and(|a| a.archive.scroll_zoom),
            "-scroll-zoom",
        ),
        (
            account.is_some_and(|a| a.archive.text_language),
            "-language",
        ),
        (
            account.is_some_and(|a| a.archive.text_size_limit),
            "-text-size",
        ),
        (
            account.is_some_and(|a| a.archive.bundle_version),
            "-version",
        ),
        (
            account.is_some_and(|a| a.archive.system_spacing),
            "-spacing",
        ),
        (
            account.is_some_and(|a| a.archive.button_subtitles),
            "-subtitles",
        ),
        (account.is_some_and(|a| a.archive.list_pins), "-list-pins"),
        (
            account.is_some_and(|a| a.archive.list_selection),
            "-list-selection",
        ),
        (
            account.is_some_and(|a| a.archive.list_primary),
            "-list-primary",
        ),
        (account.is_some_and(|a| a.archive.geometry), "-geometry"),
        (
            account.is_some_and(|a| a.origin.account_windows),
            "-windows",
        ),
        (account.is_some_and(|a| a.native_measure), "-native-measure"),
        (account.is_some_and(|a| a.uniform), "-uniform"),
        (account.is_some_and(|a| a.app_code), "-app-code"),
        (http, "-app-http"),
    ])
    .collect();
    // The account archive publishes the scene. Its array IDs must match Scene.swift.
    let catalogue = account.map_or("rust", |a| a.catalogue);
    let streams = account.map_or("", |a| a.origin.account_streams.as_str());
    let streams = super::streams::archive_suffix(streams);
    let colours = account
        .map(|a| a.archive.colour_suffix())
        .unwrap_or_default();
    let mut name = format!("{catalogue}-{unit}{suffix}{streams}{colours}");
    if account.is_some_and(|a| a.app_socket) {
        name.push_str("-socket");
    }
    if let Some(account) = account.filter(|a| a.app_code) {
        name.push_str(&account.app_services.folder_suffix());
    }
    let actor = account
        .filter(|a| !a.origin.account_actor.is_empty())
        .map(|a| a.origin.account_actor.join("\n"));
    if let Some(sources) = &actor {
        let key = exact_apple_stamp::host_manifest::sha256_hex(sources.as_bytes());
        name.push_str(&format!("-actor-{}", &key[..12]));
    }
    let target_dir = std::env::var_os("EXACT_HOURLY_PRIVATE_TARGET")
        .map(|target| PathBuf::from(target).join(&name))
        .or_else(|| {
            std::env::var_os("EXACT_HOURLY_PRODUCTS")
                .map(|products| PathBuf::from(products).with_file_name(&name))
        })
        .unwrap_or_else(|| root.join("target/skelios").join(&name));
    let directory = target_dir.to_str().ok_or("the archive path is not UTF-8")?;
    let mut args = rust_archive_in(target, directory, &package);
    if unit == "delivery" {
        args.push("--no-default-features".into());
        for feature in selected([
            (stage.refusals, "refusals"),
            (stage.origin, "origin"),
            (stage.script, "script"),
            (stage.vectors, "vectors"),
        ]) {
            args.extend(strings(&["--features", feature]));
        }
    }
    let mut flags: Vec<_> = cfgs([
        (kept, "exact_kept_mutations"),
        (kept && !development, "exact_kept_release"),
        (development, "exact_preview_clock"),
    ])
    .collect();
    if let Some(account) = account {
        let app = account.origin;
        super::streams::archive(&app.account_streams, &mut args, &mut flags);
        if !app.account_actor.is_empty() {
            origin_product::account_actor(&app.account_actor, account.app_socket, &mut args);
        }
        catalogue_flags(&mut flags, catalogue, app.account_images);
        flags.extend(cfgs([
            (
                account.button_hints || account.pointer_titles,
                "exact_advisory",
            ),
            (account.pointer_titles, "exact_pointer_titles"),
            (account.access_options, "exact_access_options"),
            (account.list_rotors, "exact_list_rotors"),
            (account.combobox, "exact_mac_combobox"),
            (account.glass_unions, "exact_glass_unions"),
            (account.window_rotors, "exact_window_rotors"),
            (account.opening_display, "exact_account_display"),
            (account.route_motion, "exact_route_motion"),
            (account.accessibility_actions, "exact_accessibility_actions"),
            (account.access_focus, "exact_access_focus"),
            (account.focus_pairs, "exact_focus_pairs"),
            (account.control_events, "exact_control_events"),
            (account.access_disabled, "exact_access_disabled"),
            (account.link_moves, "exact_link_drags"),
            (account.drag_results, "exact_drag_results"),
            (account.press_detail, "exact_press_detail"),
            (account.choice_keys, "exact_choice_keys"),
            (account.hover_pointer, "exact_hover_pointer"),
            (account.pointer_events, "exact_pointer_events"),
            (account.pointer_samples, "exact_pointer_samples"),
            (account.touch_facts, "exact_touch_facts"),
            (account.context_events, "exact_context_events"),
            (account.apple_backdrop, "exact_apple_backdrop"),
            (account.backdrop_colour, "exact_backdrop_colour"),
            (account.platform_paint, "exact_platform_paint"),
            (app.account_modal_panels, "exact_popovers"),
            (account.popover_side, "exact_popover_side"),
            (account.popover_anchor, "exact_popover_anchor"),
            (account.popover_rect, "exact_popover_rect"),
            (account.box_transforms, "exact_box_transforms"),
            (account.list_transitions, "exact_list_transitions"),
            (account.background_layers, "exact_background_layers"),
            (account.live_options, "exact_live_options"),
            (account.search_tokens, "exact_search_tokens"),
            (account.archive.root_settings, "exact_root_settings"),
            (account.picture_cache, "exact_picture_cache"),
            (account.restoration_state, "exact_restoration_state"),
            (account.archive.wall_clock, "exact_wall_clock"),
            (
                account.archive.page || account.archive.frame_counts,
                "exact_page",
            ),
            (account.archive.frame_counts, "exact_frame_counts"),
            (account.update_script, "exact_update_script"),
            (account.update_script, "exact_update_collection"),
            (update_http, "exact_update_http"),
            (app.account_secrets, "exact_app_secrets"),
            (account.archive.localized, "exact_localized"),
            (account.archive.text_language, "exact_text_language"),
            (account.archive.box_edges, "exact_box_edges"),
            (account.archive.image_fade, "exact_image_fade"),
            (account.archive.scroll_clip, "exact_scroll_clip"),
            (account.archive.hover_look, "exact_hover_look"),
            (account.archive.focus_look, "exact_focus_look"),
            (account.archive.scroll_zoom, "exact_scroll_zoom"),
            (account.archive.inset_clip, "exact_inset_clip"),
            (account.archive.button_subtitles, "exact_button_subtitles"),
            (account.archive.text_size_limit, "exact_text_size_limit"),
            (account.archive.text_line_ink, "exact_text_line_ink"),
            (
                account.archive.conditional_pan || development,
                "exact_layout_pan",
            ),
            (account.archive.slider_limits, "exact_slider_limits"),
            (account.archive.keyboard_context, "exact_keyboard_context"),
            (account.archive.shared_labels, "exact_shared_labels"),
            (account.archive.suggestions, "exact_suggestions"),
            (account.archive.update_refusals, "exact_update_refusals"),
            (account.archive.bundle_version, "exact_bundle_version"),
            (
                !(account.archive.system_spacing || development),
                super::NO_SYSTEM_SPACING,
            ),
            (account.archive.list_pins, "exact_list_pins"),
            (account.archive.list_selection, "exact_list_selection"),
            (account.archive.list_primary, "exact_list_primary"),
            (account.archive.geometry, "exact_geometry_observers"),
            (account.native_measure, "exact_native_measure"),
            (account.uniform, origin_product::TEXT),
            (account.app_code, "exact_app_library"),
            (http, "exact_app_http"),
        ]));
        if account.app_code {
            flags.extend(account.app_services.cfgs().flat_map(|name| ["--cfg", name]));
        }
        let clipboard = app.account_clipboard;
        for feature in selected([
            (clipboard, "exact-apple-session/clipboard-writer"),
            (app.account_gestures, "exact-apple-session/gestures"),
            (account.app_modules, "account-modules"),
            (app.account_files, "account-files"),
            (app.account_windows, "windows"),
            (account.uniform, origin_product::UNIFORM),
            (app.account_sources && !app.account_files, "app-sources"),
        ]) {
            args.extend(strings(&["--features", feature]));
        }
    }
    if development && !target.ends_with("-darwin") {
        flags.extend(["--cfg", IOS_DEVELOPMENT]);
    } else {
        flags.extend_from_slice(release_size_flags(target, development));
    }
    push_rustflags(&mut args, &flags);
    super::push_own_std(&mut args, target, development);
    args.push("--message-format=json".into());
    let mut cargo = catalogue::device_cargo(&root, &target_dir, &mut args)?;
    if let Some(account) = account {
        origin_product::select_code(&mut cargo, account.archive);
    }
    Ok((cargo, args))
}

#[cfg(test)]
#[allow(dead_code)]
#[path = "../../../../delivery/tests/common/mod.rs"]
pub(super) mod signed;

#[cfg(test)]
#[path = "any_expression_tests.rs"]
mod any_expression_tests;
#[cfg(test)]
use tests::check_ios_update;
#[cfg(test)]
#[path = "delivery_tests.rs"]
mod tests;
