//! A package that the app's Swift writes from an Exact window (LLP 1115.002).
use crate::{
    admit::keyed, links::hooks, plist::string_entry, select::SelectedPlan, MacosAdmissionRefusal,
    MacosAppConfig,
};
use exact_apple_tool::{build::native_views::local, reject_if, swift_sources};
use exact_plan::Plan;
use serde::{Deserialize, Serialize};

const KEY: &str = "host.macos.document";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocumentConfig {
    /// The kind that Finder shows.
    pub name: String,
    #[serde(rename = "type")]
    pub identifier: String,
    pub extension: String,
}

impl DocumentConfig {
    pub(crate) fn validate(&self) -> Result<(), String> {
        let word =
            |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
        reject_if!(self.name.trim().is_empty() || self.name.contains(char::is_control) =>
            "{KEY}.name must be the document kind that Finder shows, such as \"Lesson\"");
        let id = &self.identifier;
        let system = ["public.", "com.apple.", "dyn."];
        reject_if!(!id.contains('.') || !id.split('.').all(word)
            || system.iter().any(|prefix| id.to_ascii_lowercase().starts_with(prefix)) =>
            "{KEY}.type {id:?} must be a reverse-DNS name that your app owns, such as \"org.example.lesson\"");
        reject_if!(!word(&self.extension) =>
            "{KEY}.extension {:?} must use letters, digits or hyphens without a dot, such as \"lesson\"",
            self.extension);
        Ok(())
    }

    /// Finder shows a folder of an exported package type as one file.
    pub(crate) fn declare(&self, xml: &mut String) {
        xml.push_str("  <key>UTExportedTypeDeclarations</key>\n  <array><dict>\n");
        string_entry(xml, "UTTypeIdentifier", &self.identifier);
        string_entry(xml, "UTTypeDescription", &self.name);
        xml.push_str("  <key>UTTypeConformsTo</key>\n  <array><string>com.apple.package</string></array>\n  <key>UTTypeTagSpecification</key>\n  <dict><key>public.filename-extension</key><array><string>");
        xml.push_str(&self.extension);
        xml.push_str("</string></array></dict>\n  </dict></array>\n");
    }
}

impl MacosAppConfig {
    pub(crate) fn admit_document(&self, plan: &Plan) -> Result<(), MacosAdmissionRefusal> {
        reject_if!(self.document.is_some() && !local::has_calls(plan) && !local::has_views(plan) =>
            keyed(KEY, format!("{KEY} needs a Swift module that calls openDocument. Add one with `exact module new` and use it in app.contract, or remove the setting.")));
        Ok(())
    }
}

pub(crate) fn emit(selected: &SelectedPlan, header: &mut String, swift: &mut String) {
    swift_sources! { swift;
        selected.workspace => ["@MainActor func installMacDocumentCommands() { ExactTextDocument.installCommands() }\n"];
        !selected.workspace && selected.document => [include_str!("../swift/DocumentCommands.swift")];
        !selected.workspace && !selected.document => ["@inline(__always) func installMacDocumentCommands() {}\n"];
        !selected.document => ["@inline(__always) func installMacDocuments() {}\n"];
    }
    if !selected.document {
        return;
    }
    swift_sources!(swift; !selected.field => ["extension SessionView { @inline(__always) func commitActiveFieldDraft() -> Bool { true } }\n"]);
    // A worker counts pending Swift calls with its own turns.
    let calls = selected.archive_plan.app_modules && !selected.worker_engine;
    swift_sources!(header; calls => ["bool exact_app_modules_settled(void *);\n"]);
    hooks! { swift, calls;
        @MainActor "macModulesSettled(_ host: SessionView) -> Bool" =>
            "host.session.map { exact_app_modules_settled($0) } ?? false", "true";
    }
    hooks! { swift, selected.has_menu_host();
        @MainActor "remountMacMenus(_ host: SessionView)" =>
            "(host.menuHostStorage as? MacMenuHost)?.remountProjection()";
    }
}
