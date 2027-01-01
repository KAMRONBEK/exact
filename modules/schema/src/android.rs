//! Assemble Android permissions, features and package visibility before the application.
//! Approved components, metadata and trusted package fragments go inside it (LLP 1172.008 E10).

use crate::BundleContribution;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const BLUETOOTH_SCAN: &str = "android.permission.BLUETOOTH_SCAN";
pub const READ_EXTERNAL_STORAGE: &str = "android.permission.READ_EXTERNAL_STORAGE";

/// What a `<meta-data>` element holds: a literal value or the name of an XML file.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Metadata {
    Value(String),
    File { resource: String },
}

impl Metadata {
    fn xml(&self, name: &str) -> String {
        let (attribute, value) = match self {
            Self::Value(value) => ("value", value),
            Self::File { resource } => ("resource", resource),
        };
        format!(
            r#"<meta-data android:name="{}" android:{attribute}="{}"/>"#,
            escaped(name),
            escaped(value)
        )
    }
}

/// A validated library component. Filters contain only the canonical XML of
/// admitted actions, categories and URI data.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Component {
    pub element: String,
    pub name: String,
    pub attributes: BTreeMap<String, String>,
    pub metadata: BTreeMap<String, Metadata>,
    /// `<property>` elements, whose values are free text.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub properties: BTreeMap<String, String>,
    pub filters: Vec<String>,
}

/// A query for the apps that take one kind of link or file, such as a browser.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct QueryIntent {
    pub action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    /// The attributes of its one `<data>` element.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub data: BTreeMap<String, String>,
}

impl QueryIntent {
    pub fn xml(&self) -> String {
        let mut xml = format!(r#"<intent><action android:name="{}"/>"#, self.action);
        if let Some(name) = &self.category {
            xml.push_str(&format!(r#"<category android:name="{name}"/>"#));
        }
        if !self.data.is_empty() {
            xml.push_str("<data");
            for (key, value) in &self.data {
                xml.push_str(&format!(r#" android:{key}="{}""#, escaped(value)));
            }
            xml.push_str("/>");
        }
        xml.push_str("</intent>");
        xml
    }
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

impl Component {
    pub fn xml(&self) -> String {
        let mut xml = format!(r#"<{} android:name="{}""#, self.element, self.name);
        for (key, value) in &self.attributes {
            xml.push_str(&format!(r#" android:{key}="{}""#, escaped(value)));
        }
        xml.push('>');
        for (key, value) in &self.metadata {
            xml.push_str(&value.xml(key));
        }
        for (key, value) in &self.properties {
            let value = escaped(value);
            xml.push_str(&format!(
                r#"<property android:name="{key}" android:value="{value}"/>"#
            ));
        }
        for filter in &self.filters {
            xml.push_str(filter);
        }
        xml + &format!("</{}>", self.element)
    }
}

/// `base` with the permissions and manifest fragments `contributions` declare. A
/// permission `base` already requests is skipped, and so is a fragment whose path and text
/// both equal one already merged. Fragment paths are package-relative, so two packages may
/// ship different fragments under the same path; both are merged.
pub fn assemble_android_manifest<'a>(
    base: &str,
    contributions: impl IntoIterator<Item = &'a BundleContribution>,
) -> Result<String, String> {
    assemble_with_legacy_permissions(base, contributions, &[])
}

/// A permission also requested by another provider keeps its full range of SDKs.
pub fn assemble_with_legacy_permissions<'a>(
    base: &str,
    contributions: impl IntoIterator<Item = &'a BundleContribution>,
    through_30: &[&str],
) -> Result<String, String> {
    let open = base
        .find("<application")
        .ok_or("the base manifest has no <application> element")?;
    let close = base
        .rfind("</application>")
        .ok_or("the base manifest's <application> element has no closing tag")?;
    let mut permissions = BTreeSet::new();
    let mut never_for_location = false;
    let mut storage_through_32 = false;
    let mut merged = BTreeSet::new();
    let mut components = String::new();
    let mut application = String::from("<application");
    let mut features = String::new();
    let mut queries = String::new();
    for contribution in contributions {
        match contribution {
            BundleContribution::AndroidPermission { name }
                if !base.contains(&format!("<uses-permission android:name=\"{name}\"")) =>
            {
                permissions.insert(name.as_str());
            }
            BundleContribution::AndroidBluetoothScanNeverForLocation => never_for_location = true,
            BundleContribution::AndroidReadExternalStorageThrough32 => storage_through_32 = true,
            BundleContribution::AndroidFeature { name, required } => {
                features.push_str(&format!(
                    r#"<uses-feature android:name="{name}" android:required="{required}"/>"#
                ));
            }
            BundleContribution::AndroidQueryAction { name } => {
                queries.push_str(&format!(
                    r#"<intent><action android:name="{name}"/></intent>"#
                ));
            }
            BundleContribution::AndroidQueryIntent(intent) => queries.push_str(&intent.xml()),
            BundleContribution::AndroidQueryPackage { name } => {
                queries.push_str(&format!(r#"<package android:name="{name}"/>"#));
            }
            BundleContribution::AndroidQueryProvider { name, authorities } => {
                queries.push_str("<provider");
                if !name.is_empty() {
                    queries.push_str(&format!(r#" android:name="{name}""#));
                }
                queries.push_str(&format!(r#" android:authorities="{authorities}"/>"#));
            }
            BundleContribution::AndroidMetadata { name, value } => {
                components.push_str(&value.xml(name));
            }
            BundleContribution::AndroidApplication { attribute, value } => {
                application.push_str(&format!(r#" android:{attribute}="{value}""#));
            }
            BundleContribution::AndroidComponent(component)
                if component.element == "permission" =>
            {
                features.push_str(&component.xml());
                features.push_str(&format!(
                    r#"<uses-permission android:name="{}"/>"#,
                    component.name
                ));
            }
            BundleContribution::AndroidComponent(component) => {
                components.push_str(&component.xml());
            }
            BundleContribution::AndroidManifestFragment { path, xml }
                if merged.insert((path.as_str(), xml.as_str())) =>
            {
                for line in application_children(path, xml)?.lines() {
                    if !line.trim().is_empty() {
                        components.push_str(line);
                        components.push('\n');
                    }
                }
            }
            _ => {}
        }
    }
    let mut out = String::with_capacity(base.len() + components.len());
    out.push_str(&base[..open]);
    for &name in through_30 {
        if !permissions.contains(name)
            && !base.contains(&format!(r#"<uses-permission android:name="{name}""#))
        {
            out.push_str(&format!(
                r#"<uses-permission android:name="{name}" android:maxSdkVersion="30" />"#
            ));
        }
    }
    for name in permissions {
        let flags = if name == BLUETOOTH_SCAN && never_for_location {
            r#" android:usesPermissionFlags="neverForLocation""#
        } else if name == READ_EXTERNAL_STORAGE && storage_through_32 {
            r#" android:maxSdkVersion="32""#
        } else {
            ""
        };
        out.push_str(&format!(
            "<uses-permission android:name=\"{name}\"{flags} />\n    "
        ));
    }
    out.push_str(&features);
    if !queries.is_empty() {
        out.push_str(&format!("<queries>{queries}</queries>"));
    }
    out.push_str(&application);
    out.push_str(&base[open + "<application".len()..close]);
    out.push_str(&components);
    out.push_str(&base[close..]);
    Ok(out)
}

/// The text inside a fragment's `<application>` element; empty for `<application/>`.
fn application_children<'a>(path: &str, xml: &'a str) -> Result<&'a str, String> {
    let open = xml
        .find("<application")
        .ok_or_else(|| format!("{path} has no <application> element"))?;
    let end = open
        + xml[open..]
            .find('>')
            .ok_or_else(|| format!("{path}: unterminated <application> tag"))?;
    if xml[..end].ends_with('/') {
        return Ok("");
    }
    let close = xml
        .rfind("</application>")
        .filter(|&close| close > end)
        .ok_or_else(|| format!("{path}: <application> has no closing tag"))?;
    Ok(&xml[end + 1..close])
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="app.example">
    <uses-permission android:name="android.permission.INTERNET" />
    <application android:label="App">
        <activity android:name=".MainActivity" android:exported="true" />
    </application>
</manifest>
"#;

    fn fragment(path: &str, body: &str) -> BundleContribution {
        BundleContribution::AndroidManifestFragment {
            path: path.into(),
            xml: format!(
                "<manifest xmlns:android=\"http://schemas.android.com/apk/res/android\">\n    <application>\n{body}    </application>\n</manifest>\n"
            ),
        }
    }

    #[test]
    fn a_location_reader_keeps_its_permission_beside_a_bluetooth_scan() {
        let fine = "android.permission.ACCESS_FINE_LOCATION";
        let permission = BundleContribution::AndroidPermission { name: fine.into() };
        let manifest = assemble_with_legacy_permissions(BASE, &[permission], &[fine]).unwrap();
        assert_eq!(manifest.matches(fine).count(), 1);
        assert!(!manifest.contains("maxSdkVersion"));
    }

    #[test]
    fn fragments_join_the_application_and_permissions_precede_it() {
        let receiver = "        <receiver android:name=\"a.B\" android:exported=\"false\" />\n";
        let contributions = [
            BundleContribution::AndroidPermission {
                name: "android.permission.INTERNET".into(),
            },
            BundleContribution::AndroidPermission {
                name: "android.permission.POST_NOTIFICATIONS".into(),
            },
            fragment("android/AndroidManifest.xml", receiver),
            fragment("android/AndroidManifest.xml", receiver),
        ];
        let out = assemble_android_manifest(BASE, &contributions).unwrap();
        assert_eq!(out.matches("android.permission.INTERNET").count(), 1);
        let permission = out.find("android.permission.POST_NOTIFICATIONS").unwrap();
        let application = out.find("<application").unwrap();
        let activity = out.find(".MainActivity").unwrap();
        let component = out.find("android:name=\"a.B\"").unwrap();
        let close = out.find("</application>").unwrap();
        assert!(permission < application && activity < component && component < close);
        assert_eq!(out.matches("a.B").count(), 1);

        let empty = BundleContribution::AndroidManifestFragment {
            path: "x.xml".into(),
            xml: "<manifest><application/></manifest>".into(),
        };
        assert_eq!(assemble_android_manifest(BASE, &[empty]).unwrap(), BASE);
        let broken = BundleContribution::AndroidManifestFragment {
            path: "broken.xml".into(),
            xml: "<manifest><application></manifest>".into(),
        };
        assert!(assemble_android_manifest(BASE, &[broken]).is_err());
        assert!(assemble_android_manifest("<manifest/>", []).is_err());
    }

    #[test]
    fn distinct_fragments_sharing_a_path_both_merge_and_duplicates_merge_once() {
        let path = "android/AndroidManifest.xml";
        let receiver =
            "        <receiver android:name=\"a.Receiver\" android:exported=\"false\" />\n";
        let service = "        <service android:name=\"b.Service\" android:exported=\"false\" />\n";
        let contributions = [
            fragment(path, receiver),
            fragment(path, service),
            fragment(path, receiver),
        ];
        let out = assemble_android_manifest(BASE, &contributions).unwrap();
        assert_eq!(
            out.matches("android:name=\"a.Receiver\"").count(),
            1,
            "{out}"
        );
        assert_eq!(
            out.matches("android:name=\"b.Service\"").count(),
            1,
            "{out}"
        );
        let close = out.find("</application>").unwrap();
        assert!(out.find("b.Service").unwrap() < close);
    }
}
