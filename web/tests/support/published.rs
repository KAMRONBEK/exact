//! What a build published, for a test that records its bytes.

use std::{collections::BTreeMap, fs, path::Path};

#[path = "../../../plan/tests/support/digests.rs"]
mod digests;

/// Every file under `site`, which `built` made from `app`, by its path from there. The
/// `inputs_sha256` of a development site's provenance record covers the plan with its header, so
/// it moves with every change of the plan format. The record here has the digest of `app`'s plan
/// without the header's digests in the place of the digest that this build reported.
pub fn files(app: &Path, site: &Path, built: &exact_op::Envelope) -> BTreeMap<String, Vec<u8>> {
    let mut files = BTreeMap::new();
    let mut dirs = vec![site.to_owned()];
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
                continue;
            }
            let name = path.strip_prefix(site).unwrap().to_str().unwrap();
            files.insert(name.replace('\\', "/"), fs::read(&path).unwrap());
        }
    }
    if let Some(record) = files.get_mut("provenance.json") {
        let plan = contract::compile_path(&app.join("app.contract")).unwrap();
        let plan = contract::plan_digest(&digests::without_digests(plan.encode()));
        let inputs = built.receipt.input["inputs_sha256"].as_str().unwrap();
        assert_eq!(inputs.len(), plan.len());
        let field = |digest: &str| format!(r#""inputs_sha256":"{digest}""#);
        let text = std::str::from_utf8(record).unwrap();
        assert_eq!(text.matches(&field(inputs)).count(), 1, "{text}");
        *record = text.replace(&field(inputs), &field(&plan)).into_bytes();
    }
    files
}
