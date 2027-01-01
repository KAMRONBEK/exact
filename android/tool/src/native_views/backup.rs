//! Only the app decides which files Android may copy to a new device.

use super::{channels, write, BundleContribution, Result};
use crate::hybrid_verify::{xml_file, HybridTools};
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;

const FORMATS: [(&str, &str, &str); 2] = [
    (
        "fullBackupContent",
        "0x010104eb",
        "res/xml/exact_backup.xml",
    ),
    (
        "dataExtractionRules",
        "0x0101063e",
        "res/xml/exact_extraction.xml",
    ),
];

pub(crate) fn attribute(name: &str) -> bool {
    name == "allowBackup" || FORMATS.iter().any(|(attr, _, _)| *attr == name)
}

pub(super) fn owns(path: &str) -> bool {
    FORMATS.iter().any(|(_, _, file)| *file == path)
}

fn rules(settings: &Value) -> Option<[String; 2]> {
    let entries = settings["backupExcludes"]
        .as_array()
        .filter(|v| !v.is_empty())?;
    let mut excludes = String::new();
    // The manifest schema restricts both fields to literal names safe in XML.
    for entry in entries {
        let domain = entry["domain"].as_str().unwrap();
        let path = entry["path"].as_str().unwrap();
        excludes.push_str(&format!(r#"<exclude domain="{domain}" path="{path}"/>"#));
    }
    Some([
        format!("<full-backup-content>{excludes}</full-backup-content>"),
        format!("<data-extraction-rules><cloud-backup>{excludes}</cloud-backup><device-transfer>{excludes}</device-transfer></data-extraction-rules>"),
    ])
}

pub(super) fn stage(
    dir: &Path,
    settings: &Value,
    contributions: &mut Vec<BundleContribution>,
) -> Result<()> {
    let Some(xml) = rules(settings) else {
        return Ok(());
    };
    let folder = dir.join(channels::RESOURCES).join("xml");
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    for ((attribute, _, file), contents) in FORMATS.into_iter().zip(xml) {
        let name = file.trim_start_matches("res/xml/");
        write(&folder, name, contents)?;
        contributions.push(BundleContribution::AndroidApplication {
            attribute: attribute.into(),
            value: format!("@xml/{}", name.trim_end_matches(".xml")),
        });
    }
    Ok(())
}

/// Compare the element names, nesting and literal attributes in the linked AAPT2 tree.
fn matches_xml(xml: &str, tree: &str) -> Result<bool> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| e.to_string())?;
    let mut rows = tree.lines();
    for node in doc.descendants().filter(roxmltree::Node::is_element) {
        let indent = "    ".repeat(node.ancestors().count() - 2);
        let element = format!("{indent}E: {} ", node.tag_name().name());
        if !rows.next().is_some_and(|line| line.starts_with(&element)) {
            return Ok(false);
        }
        for attr in node.attributes() {
            let name = format!("{indent}  A: {}=", attr.name());
            let value = rows.next().and_then(|line| line.strip_prefix(&name));
            if value.and_then(crate::verify::quoted) != Some(attr.value()) {
                return Ok(false);
            }
        }
    }
    Ok(rows.next().is_none())
}

pub(crate) fn verify(
    tree: &str,
    entries: &HashMap<&str, &[u8]>,
    manifest: Option<&contract::Manifest>,
    app: Option<&Path>,
    tools: &dyn HybridTools,
) -> Result<()> {
    let rules = manifest.and_then(|m| rules(&m.json["host"]["android"]));
    let expected = rules
        .map(|xml| tools.resource_table().map(|table| (xml, table)))
        .transpose()?;
    for (i, (name, id, file)) in FORMATS.into_iter().enumerate() {
        let attr = format!("{name}({id})");
        let values = crate::verify::attribute(tree, "      E: application ", &attr);
        let valid = match (values.as_deref(), &expected) {
            (Some([]), None) => !entries.contains_key(file),
            (Some([value]), None) if !entries.contains_key(file) => {
                let authored = app
                    .map(|dir| crate::app_code_aars::author_attribute(dir, name))
                    .transpose()?
                    .flatten();
                match authored.as_deref() {
                    Some(flag @ ("true" | "false")) => flag == *value,
                    Some(resource) if resource.starts_with("@xml/") => {
                        let path = format!("res/{}.xml", &resource[1..]);
                        entries.contains_key(path.as_str())
                            && xml_file(&tools.resource_table()?, value, &path)
                    }
                    _ => false,
                }
            }
            (Some([reference]), Some((xml, table))) => {
                entries.contains_key(file)
                    && xml_file(table, reference, file)
                    && matches_xml(&xml[i], &tools.compiled_xml(file)?)?
            }
            _ => false,
        };
        reject_if!(!valid => "Android {name} or {file} disagrees with host.android.backupExcludes. Rebuild the APK and verify it with --app-dir.");
    }
    Ok(())
}
