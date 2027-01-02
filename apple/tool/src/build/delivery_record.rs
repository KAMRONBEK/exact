//! Evidence of the links in one iOS executable, kept beside the archived app.
use super::*;
use exact_core_link::StyleReader;

pub const EXPRESSION_RECORD: &str = "linked-expressions.json";

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LinkedValues {
    /// Account collections use the origin envelope and dynamic style readers.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub account: bool,
    pub bodies: Vec<Vec<u8>>,
    /// Whether the kind list distinguishes native controls that share a node or event.
    #[serde(default)]
    pub native_controls: bool,
    pub styles: Vec<String>,
    /// The style or account archive readers the linker knew how to name.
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

fn account_kinds(plan: &exact_plan::Plan, any: bool) -> std::result::Result<Vec<String>, String> {
    let mut kinds = exact_core_link::kinds(plan)?;
    kinds.extend(crate::selection::registry_kinds(plan));
    let code = exact_core_link::archive_code(plan);
    kinds.extend(
        crate::selection::account_readers(if any {
            code.with_any_expression()
        } else {
            code
        })
        .map(String::from),
    );
    kinds.sort_unstable();
    Ok(kinds)
}

impl LinkedValues {
    pub fn account(plan: &exact_plan::Plan, any: bool) -> std::result::Result<Self, String> {
        Ok(Self {
            account: true,
            native_controls: true,
            bodies: Vec::new(),
            styles: Vec::new(),
            readers: crate::selection::account_flags(Default::default())
                .map(|(name, _)| name.to_owned())
                .collect(),
            kinds: None,
            any_expression: Some(AnyExpression {
                instructions: exact_core_link::Reach::instructions(plan),
                kinds: account_kinds(plan, any)?,
            }),
        })
    }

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
            account: false,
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

    pub(in crate::build) fn installed_kinds(&self) -> Option<&[String]> {
        self.any_expression
            .as_ref()
            .map(|open| open.kinds.as_slice())
            .or(self.kinds.as_deref())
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
    /// An empty list means no compiled sources. Older records omit the list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compiled_sources: Option<Vec<String>>,
    /// Names and type digests of the functions available to `exact:app`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direct_functions: Option<Vec<(String, String)>>,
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
            compiled_sources: None,
            direct_functions: None,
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
    pub fn plan_name(&self) -> &'static str {
        if self.links.account {
            "origin.plan"
        } else {
            "hello.plan"
        }
    }

    pub fn decode_update(&self, bytes: &[u8]) -> std::result::Result<exact_plan::Plan, String> {
        if self.links.account {
            crate::selection::account_update(bytes)
        } else {
            exact_plan::Plan::decode(bytes)
                .map_err(|e| format!("Cannot read hello.plan ({e:?}). Rebuild the candidate."))
        }
    }

    pub fn admit_update(&self, plan: &exact_plan::Plan) -> std::result::Result<(), String> {
        let (links, host) = if self.links.account {
            (
                crate::selection::account_links(plan),
                exact_core_plan::AdmissionHost::UIKit,
            )
        } else {
            contract::target_links("ios", plan)
        };
        links
            .admit_update::<true, { u32::MAX }>(host, plan)
            .map(drop)
    }

    /// Resolve each call against the installed library and the candidate script.
    pub fn check_sources(
        &self,
        plan: &exact_plan::Plan,
        script: Option<&[u8]>,
    ) -> std::result::Result<(), String> {
        let Some(installed) = &self.compiled_sources else {
            return Ok(());
        };
        let mut native = Vec::new();
        for name in exact_core_plan::app_source_names(plan) {
            if installed.iter().any(|f| f == name) {
                native.push(name.to_owned());
            } else if !self.reads_script || script.is_none() {
                return Err(format!("The installed app lacks the compiled function `{name}`. Ship a new binary or remove the call."));
            }
        }
        if let Some(bytes) = script.filter(|_| self.reads_script) {
            let keeps = exact_js_ibex::secret_grants(bytes).map_err(|e| {
                format!("Cannot verify app.ibc ({e:?}). Recompile the app's TypeScript.")
            })?;
            if app_direct(Some(bytes)) {
                exact_js_ibex::capsec_direct::check_direct_signatures(
                    bytes,
                    self.direct_functions.as_deref().unwrap_or_default(),
                )
                .map_err(|why| {
                    format!(
                        "{why} Ship a new binary or restore the installed function and its types."
                    )
                })?;
                if self.direct_functions.is_none() {
                    return Err("The installed app cannot load exact:table. Ship a new binary or remove the import.".into());
                }
                exact_js_ibex::IbexAppCarrier::verify_sending_with_direct(
                    plan,
                    bytes,
                    &native,
                    !keeps.is_empty(),
                )?;
            } else {
                check_exports(plan, bytes, &native, !keeps.is_empty())?;
            }
        }
        Ok(())
    }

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
        // The account engine reads styles dynamically, without generated UIKit cases.
        if self.links.account {
            return Ok(StyleGaps::default());
        }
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
        let own = self.links.installed_kinds().ok_or(
            "iOS plan kinds not checked. Rebuild the app to record the controls it links.",
        )?;
        let mut kinds = if self.links.account {
            account_kinds(plan, false)?
        } else {
            exact_core_link::kinds(plan)?
        };
        kinds.retain(|kind| own.binary_search(kind).is_err());
        if self.links.account && !kinds.is_empty() {
            // The first account records listed only expression readers.
            let legacy = exact_plan::code_links::Archive::default().with_any_expression();
            let known = |kind: &String| {
                !kind.starts_with("archive.")
                    || self.links.readers.contains(kind)
                    || (self.links.readers.is_empty()
                        && crate::selection::account_readers(legacy).any(|name| name == kind))
            };
            if !kinds.iter().any(known) {
                return Err(format!("iOS plan kinds not checked. This older build record cannot establish support for {}. Test the update on that build before publication.",kinds.join(", ")));
            }
            kinds.retain(known);
        }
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

pub(super) fn each_expression<'a>(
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

pub(in crate::build) fn record_links(
    product: &Product,
    bootstrap: Option<&[u8]>,
    links: Option<&LinkedValues>,
    hooks: &swift_hooks::SwiftHooks,
    dir: &Path,
    origin: Option<&origin::Origin>,
    direct: bool,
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
        app_http: Some(origin.map_or_else(|| hooks.ibex_http(), |app| app.actor_http)),
        compiled_sources: Some(app_code::compiled_sources(
            hooks.app_code,
            dir,
            app_code::Host::Ios,
        )?),
        direct_functions: if direct {
            Some(
                app_code::direct::inspect(dir, app_code::Host::Ios)?
                    .functions
                    .into_iter()
                    .map(|f| (f.name.clone(), f.digest()))
                    .collect(),
            )
        } else {
            None
        },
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
