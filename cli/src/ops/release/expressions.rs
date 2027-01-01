//! Delivery preflight for one archived iOS executable (LLP 1172.014 E2, E7).
use super::*;
use exact_apple_tool::build::delivery::{BuildRecord, EXPRESSION_RECORD};
use exact_delivery::prepare::{open_input, PlanCheck};
use exact_delivery::{encode_hex, BOOTSTRAP_LIMIT};
use exact_trust::sha256_bytes;
use sha2::{Digest, Sha256};
use std::{
    cell::{Cell, RefCell},
    io::Read,
};

pub(super) struct Build {
    record: BuildRecord,
    bundle: PathBuf,
    digest: [u8; 32],
    coverage: Cell<Coverage>,
    notes: RefCell<Notes>,
}

#[derive(Default)]
struct Notes {
    unrecorded: Vec<String>,
    unknown_http: Vec<Option<String>>,
}

#[derive(Clone, Copy, Default)]
enum Coverage {
    #[default]
    Unchecked,
    AdmissionRefused,
    Compared {
        bodies: usize,
        styles: usize,
        kinds: usize,
    },
}

impl Build {
    pub fn load(cwd: &Path, selection: &str) -> Result<Self, String> {
        let (pin, path) = selection.split_once(':').ok_or(
            "Use RECORD_SHA256:EXECUTABLE with the digest from the trusted build receipt.",
        )?;
        let executable = cwd.join(path);
        let bundle = executable
            .parent()
            .filter(|p| p.file_name().is_some())
            .ok_or("Supply the executable inside the archived .app.")?;
        let path = bundle.with_file_name(EXPRESSION_RECORD);
        let open = |p: &Path| {
            open_input(p)
                .map_err(|e| format!("Restore {} from the release build ({e}).", p.display()))
        };
        let mut raw = Vec::new();
        open(&path)?
            .read_to_end(&mut raw)
            .map_err(|e| e.to_string())?;
        let digest = sha256_bytes(&raw);
        if encode_hex(digest) != pin {
            return Err("Record digest mismatch. Restore the original record.".into());
        }
        let invalid = "Use the version 2 record from the iOS release build. Earlier records lack style values.";
        let record: BuildRecord = serde_json::from_slice(&raw)
            .map_err(|e| format!("Invalid build record ({e}). {invalid}"))?;
        if record.version != 2 || record.target != "ios-arm64" || !record.links.is_sorted() {
            return Err(invalid.into());
        }
        let mut hash = Sha256::new();
        std::io::copy(&mut open(&executable)?, &mut hash).map_err(|e| e.to_string())?;
        if record.executable_sha256 != encode_hex(hash.finalize().into()) {
            return Err("Executable digest mismatch. Restore the original app.".into());
        }
        Ok(Self {
            record,
            bundle: bundle.to_owned(),
            digest,
            coverage: Cell::default(),
            notes: RefCell::default(),
        })
    }

    pub fn check_source(&self, cwd: &Path) -> Result<Outcome, String> {
        let path = self.bundle.join("delivery.json");
        let file = open_input(&path)
            .map_err(|e| format!("Restore {} from the release build ({e}).", path.display()))?;
        let mut bytes = Vec::new();
        file.take(BOOTSTRAP_LIMIT as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.len() > BOOTSTRAP_LIMIT {
            return Err(format!("delivery.json exceeds {BOOTSTRAP_LIMIT} bytes. Restore the file from the selected build."));
        }
        let bootstrap = encode_hex(sha256_bytes(&bytes));
        let path = cwd.join("app.contract");
        let compiled = contract::compile_path_ported_for_target(&path, "ios")
            .map_err(|errors| errors[0].to_string())?;
        let contract::PortCompiled::Ordinary(plan, _) = compiled else {
            return Err("Use prepared updates for an app with an origin collection.".into());
        };
        // Only a prepared update has a verified recovery plan for older records.
        // It also brings app.ibc, which the source check cannot see.
        self.verify_plan(None, &bootstrap, &[], ("hello.plan", &plan.encode()))?;
        let installed: exact_delivery::DeliveryBootstrap = serde_json::from_slice(&bytes)
            .map_err(|e| format!("Restore delivery.json from the selected build ({e})."))?;
        let needs = exact_apple_tool::build::delivery::ios_source_needs(cwd, &plan)?;
        let missing: Vec<_> =
            exact_delivery::missing_capabilities(&needs, &installed.linked_capabilities)
                .map_err(|what| format!("The update changes {what}. Restore the installed definitions or ship a new binary."))?
                .collect();
        if !missing.is_empty() {
            return Err(format!("The selected build does not list {} in delivery.json. Ship a build with these capabilities or check a prepared update with its recovery plan.", missing.join(", ")));
        }
        let mut out = Outcome::new(
            json!({"state":"checked", "target":"ios-arm64", "bootstrap_sha256":bootstrap,
                   "plan_decoding":"pending"}),
            "Checked the iOS source plan. Check the prepared update separately before publishing.",
        );
        if let Ok((_, root)) = exact_trust::parse_root(installed.root_text.as_bytes()) {
            out.findings
                .extend(crate::ops::signing::archive_warning(&root));
        }
        Ok(out)
    }

    pub fn receipt(&self, out: Outcome) -> Outcome {
        let mut out = self.coverage(out);
        let notes = self.notes.borrow();
        if !notes.unrecorded.is_empty() {
            out.result["ios_styles"]["unrecorded"] = json!(notes.unrecorded);
            out.text.push_str(&format!(
                " This older record cannot confirm support for {}. A new store build records these style readers.",
                notes.unrecorded.join("; ")
            ));
        }
        if !notes.unknown_http.is_empty() {
            out.result["ios_http"] = json!({"status":"not checked"});
            let routes: Vec<_> = notes.unknown_http.iter().flatten().collect();
            if !routes.is_empty() {
                out.result["ios_http"]["routes"] = json!(routes);
            }
            for route in &notes.unknown_http {
                let prefix = route_prefix(route.as_deref());
                out.text.push_str(&format!(" {prefix}This older record cannot confirm support for exact:http. Test the signed update on that build before publication."));
            }
        }
        out
    }

    fn coverage(&self, mut out: Outcome) -> Outcome {
        let (bodies, styles, kinds) = match self.coverage.get() {
            // An identical publication retry reuses the approval bound to this record.
            Coverage::Unchecked if out.result["state"] == "unchanged" => (0, 0, 0),
            Coverage::Unchecked => return unchecked(out),
            Coverage::AdmissionRefused => {
                let mut out = unchecked(out);
                out.result["ios_admission"] = json!({"status":"refused"});
                return out;
            }
            Coverage::Compared {
                bodies,
                styles,
                kinds,
            } => (bodies, styles, kinds),
        };
        if out.result.is_null() {
            out.result = json!({"plan_decoding":"pending"});
        }
        let exe = &self.record.executable_sha256;
        let expressions_status = if bodies == 0 { "checked" } else { "refused" };
        let style_status = if styles == 0 { "partial" } else { "refused" };
        let exclusions = [
            "runtime results of open style expressions, animation playback and layout admission",
            "native providers",
            "imported modules",
            "bytecode execution (app.ibc)",
            "origin collection writes",
            "other installed builds",
            "Android",
            "update safety",
        ];
        let mut coverage = json!({
            "builds":1,"executable_sha256":exe,
            "bootstrap_sha256":self.record.bootstrap_sha256,
            "record_sha256":encode_hex(self.digest),"record_trust":"operator-supplied build digest",
            "not_checked":exclusions
        });
        let mut expressions = coverage.clone();
        expressions["status"] = json!(expressions_status);
        let any = self.record.links.any_expression.is_some();
        expressions["scope"] = json!(if any {
            "hello.plan evaluator instructions"
        } else {
            "hello.plan evaluator wire bytes"
        });
        expressions["missing_uses"] = json!(bodies);
        out.result["ios_expressions"] = expressions;
        let mut native = coverage.clone();
        native["status"] = json!(if kinds == 0 { "checked" } else { "refused" });
        native["scope"] =
            json!("hello.plan kinds of element, attribute, event, command and declaration");
        native["missing_kinds"] = json!(kinds);
        out.result["ios_kinds"] = native;
        coverage["status"] = json!(style_status);
        coverage["scope"] =
            json!("hello.plan generated UIKit style cases, display scope and paint readers");
        coverage["missing_bindings"] = json!(styles);
        out.result["ios_styles"] = coverage;
        out.text.push_str(&format!(" iOS hello.plan expressions {expressions_status}, style coverage {style_status} for one build ({exe}) using the supplied build digest. The check excludes {}.", exclusions.join(", ")));
        out
    }
}

fn route_prefix(route: Option<&str>) -> String {
    route.map_or_else(String::new, |name| format!("route {name}: "))
}

impl PlanCheck for Build {
    fn record_sha256(&self) -> [u8; 32] {
        self.digest
    }

    fn verify(
        &self,
        route: Option<&str>,
        bootstrap_sha256: &str,
        prior: &[u8],
        plan: (&str, &[u8]),
        script: Option<&[u8]>,
    ) -> Result<(), String> {
        let compared = self.verify_plan(route, bootstrap_sha256, prior, plan);
        let sends = exact_apple_tool::build::app_http(script);
        // A refusal of this build's plan leaves the transport just as uncertain.
        let same_build = !matches!(self.coverage.get(), Coverage::Unchecked);
        if sends && same_build && self.record.app_http.is_none() {
            let mut notes = self.notes.borrow_mut();
            notes.unknown_http.push(route.map(String::from));
        }
        compared?;
        if self.record.reads_script && script.is_none() {
            return Err("The selected build opens app.ibc of every update, also when no call is left, but the manifest omits it. Include the app.ibc of the earlier release.".into());
        }
        if sends && self.record.app_http == Some(false) {
            return Err("app.ibc needs exact:http (net.fetch). Ship an iOS build with the HTTP transport or remove the request from app.ts.".into());
        }
        Ok(())
    }
}

impl Build {
    fn verify_plan(
        &self,
        route: Option<&str>,
        bootstrap_sha256: &str,
        prior: &[u8],
        (name, bytes): (&str, &[u8]),
    ) -> Result<(), String> {
        self.coverage.set(Coverage::Unchecked);
        if self.record.bootstrap_sha256.as_deref() != Some(bootstrap_sha256) {
            return Err(
                "iOS expressions and styles not checked. Bootstrap digest mismatch. Use delivery.json from the selected build.".into(),
            );
        }
        // A build writes a record only for an app that opens hello.plan.
        if name != "hello.plan" {
            return Err(format!("The selected build does not open {name}. Remove it from the manifest, or check an app with an origin collection without --ios-build."));
        }
        let plan = exact_plan::Plan::decode(bytes)
            .map_err(|e| format!("Cannot read hello.plan ({e:?}). Rebuild the candidate."))?;
        let (links, host) = contract::target_links("ios", &plan);
        links
            .admit_update::<true, { u32::MAX }>(host, &plan)
            .inspect_err(|_| self.coverage.set(Coverage::AdmissionRefused))?;
        let recovery = (!self.record.links.native_controls)
            .then(|| exact_plan::Plan::decode(prior).ok())
            .flatten();
        let kinds = self.record.missing_kinds(&plan, recovery.as_ref())?;
        let mut missing = 0;
        let mut offsets = Vec::new();
        self.record.each_missing(&plan, |offset| {
            missing += 1;
            if offsets.len() < 4 && !offsets.contains(&offset) {
                offsets.push(offset);
            }
        })?;
        use exact_core_plan::AdmissionSite;
        let gaps = self
            .record
            .style_gaps(&plan)
            .map_err(|e| format!("iOS expressions and styles not checked. {e}"))?;
        let locations = |ids: Vec<exact_plan::BindingsId>| {
            let mut seen = std::collections::BTreeSet::new();
            let mut out = Vec::new();
            for id in ids {
                match AdmissionSite::Binding(id).style_property(&plan) {
                    Some((property, offset)) if seen.insert(property.clone()) => {
                        out.push(format!("{property} at offset {offset}"));
                    }
                    Some(_) => {}
                    None => out.push(format!("binding {}", id.0)),
                }
            }
            out
        };
        let names: Vec<_> = locations(gaps.missing)
            .iter()
            .map(|location| AdmissionSite::update_style_refusal(location))
            .collect();
        self.notes.borrow_mut().unrecorded.extend(
            locations(gaps.unrecorded)
                .into_iter()
                .map(|location| format!("{}{location}", route_prefix(route))),
        );
        self.coverage.set(Coverage::Compared {
            bodies: missing,
            styles: names.len(),
            kinds: kinds.len(),
        });
        let mut gaps = Vec::new();
        if missing != 0 {
            let noun = if missing == 1 { "use" } else { "uses" };
            gaps.push(format!("evaluator.body-unlinked: {missing} {noun} in hello.plan at code offsets {offsets:?}"));
        }
        let count = names.len();
        if count != 0 {
            let names = names.join(" ");
            let names = names.trim_end_matches('.');
            let noun = if count == 1 { "binding" } else { "bindings" };
            gaps.push(format!(
                "style.value-unlinked: {count} {noun} in hello.plan. {names}"
            ));
        }
        if !kinds.is_empty() {
            let names = kinds[..kinds.len().min(4)].join(", ");
            let noun = if kinds.len() == 1 { "kind" } else { "kinds" };
            gaps.push(format!(
                "plan.kind-unlinked: {} {noun} in hello.plan that the build does not use ({names})",
                kinds.len()
            ));
        }
        if !gaps.is_empty() {
            return Err(format!(
                "{}. Ship a new binary or revert the edit for executable {}.",
                gaps.join(". "),
                self.record.executable_sha256
            ));
        }
        Ok(())
    }
}

pub(super) fn unchecked(mut out: Outcome) -> Outcome {
    out.result = json!({
        "ios_expressions": {"status": "not checked"},
        "ios_styles": {"status": "not checked"},
        "ios_kinds": {"status": "not checked"},
        "plan_decoding": "pending"
    });
    out
}

#[test]
fn ios_update_checks_target_admission_even_when_the_build_has_a_length_reader() {
    use contract_lower::{style_names::STYLE_NAMES, tags::AttrTarget};
    use exact_apple_tool::build::delivery::LinkedValues;
    use exact_schema::StyleId;
    let plan = |value| {
        contract::compile(&format!(
            "component App:\n  view:\n    view margin-top={value}\n"
        ))
        .unwrap()
    };
    let installed = plan("24");
    let links = LinkedValues::collect(&installed, false, true).unwrap();
    let record = BuildRecord::new(b"app", Some(b"bootstrap"), links);
    let bootstrap = record.bootstrap_sha256.clone().unwrap();
    let build = Build {
        record,
        bundle: PathBuf::new(),
        digest: [0; 32],
        coverage: Cell::default(),
        notes: RefCell::default(),
    };
    let check = |p: &exact_plan::Plan| {
        build.verify_plan(None, &bootstrap, &[], ("hello.plan", &p.encode()))
    };
    check(&plan(r#""-21474836.47%""#)).unwrap();
    let mut refused = 0;
    for value in [r#""-33.333%""#, "-1e38", "1e38"] {
        let mut candidate = plan(value);
        let index = candidate.bindings.iter().position(|b| b.written).unwrap();
        for id in StyleId::ALL {
            candidate.bindings.to_mut()[index].id = id.bit() as u16;
            let wire = exact_plan::Plan::decode(&candidate.encode()).unwrap();
            let (links, host) = contract::target_links("ios", &wire);
            if !links
                .admit_on(host, &wire, |_, _| {})
                .unwrap()
                .missing
                .is_empty()
            {
                let why = check(&wire).unwrap_err();
                let property = STYLE_NAMES
                    .iter()
                    .find_map(|&(name, _, ref target)| {
                        matches!(target, AttrTarget::Styles([row]) if *row == id).then_some(name)
                    })
                    .map(str::to_owned)
                    .unwrap_or_else(|| id.name().replace('_', "-"));
                assert!(
                    why.contains(&format!("View element 0, {property} at offset ")),
                    "{id:?}: {why}"
                );
                refused += 1;
            }
        }
    }
    eprintln!("{refused} refusals across {} styles", StyleId::COUNT);
    assert!(refused >= StyleId::COUNT);
}
