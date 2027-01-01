//! Delivery preflight for one archived iOS executable (LLP 1172.014 E2, E7).
use super::*;
use exact_apple_tool::build::delivery::{BuildRecord, EXPRESSION_RECORD};
use exact_delivery::prepare::{open_input, PlanCheck};
use exact_delivery::{encode_hex, BOOTSTRAP_LIMIT};
use exact_trust::sha256_bytes;
use sha2::{Digest, Sha256};
use std::{cell::Cell, io::Read};

pub(super) struct Build {
    record: BuildRecord,
    bundle: PathBuf,
    digest: [u8; 32],
    coverage: Cell<Coverage>,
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
        self.verify(&bootstrap, &[], &plan.encode())?;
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

    pub fn receipt(&self, mut out: Outcome) -> Outcome {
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
            "other style readers, including display scope and paint options",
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
            json!("hello.plan generated UIKit style cases and selected reader keys");
        coverage["missing_bindings"] = json!(styles);
        out.result["ios_styles"] = coverage;
        out.text.push_str(&format!(" iOS hello.plan expressions {expressions_status}, style coverage {style_status} for one build ({exe}) using the supplied build digest. The check excludes {}.", exclusions.join(", ")));
        out
    }
}

impl PlanCheck for Build {
    fn record_sha256(&self) -> [u8; 32] {
        self.digest
    }

    fn verify(&self, bootstrap_sha256: &str, prior: &[u8], bytes: &[u8]) -> Result<(), String> {
        self.coverage.set(Coverage::Unchecked);
        if self.record.bootstrap_sha256.as_deref() != Some(bootstrap_sha256) {
            return Err(
                "iOS expressions and styles not checked. Bootstrap digest mismatch. Use delivery.json from the selected build.".into(),
            );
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
        let mut names = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        self.record
            .each_missing_style_binding(&plan, |id| {
                use exact_core_plan::{AdmissionSite, BindingKey};
                let row = plan.binding(id);
                let name = row.style_id().map_or("style", |id| id.name());
                let offset = row.expr.offset;
                let site = AdmissionSite::Binding(id).style_element(&plan);
                if seen.insert((site.clone(), name)) {
                    use contract_lower::{style_names::STYLE_NAMES, tags::AttrTarget};
                    let property = STYLE_NAMES
                        .iter()
                        .find_map(|&(attr, _, ref target)| {
                            matches!(target, AttrTarget::Styles([id]) if id.name() == name)
                                .then_some(attr)
                        })
                        .unwrap_or(name);
                    names.push(match site {
                        Some(site) => format!("{site}, {property} at offset {offset}"),
                        None => format!("{property} at offset {offset}"),
                    });
                }
            })
            .map_err(|e| format!("iOS expressions and styles not checked. {e}"))?;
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
            let names = names.join(", ");
            let noun = if count == 1 { "binding" } else { "bindings" };
            gaps.push(format!(
                "style.value-unlinked: {count} {noun} in hello.plan ({names})"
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
                "{} for executable {}. Ship a new binary or revert the edit.",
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
    };
    let check = |p: &exact_plan::Plan| build.verify(&bootstrap, &[], &p.encode());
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
                assert!(
                    why.contains(&id.name().replace('_', "-")) && why.contains("View element"),
                    "{id:?}: {why}"
                );
                refused += 1;
            }
        }
    }
    eprintln!("{refused} refusals across {} styles", StyleId::COUNT);
    assert!(refused >= StyleId::COUNT);
}
