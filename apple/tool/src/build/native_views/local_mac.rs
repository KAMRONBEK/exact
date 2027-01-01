//! Mac launch handlers for Finder files and widget links (LLP 1115.002, LLP 1126.001 WP16).
use super::{check_macos, local, messages, Packages, Path, Plan, WidgetFiles};
use serde_json::Value;
use std::fs;

pub fn macos(plan: &Plan, app: &Path) -> Result<Packages, String> {
    macos_mapped(plan, app, None)
}

pub fn macos_mapped(
    plan: &Plan,
    app: &Path,
    map: Option<&contract::SourceMap>,
) -> Result<Packages, String> {
    let mut packages = check_macos(plan, app, map).map_err(messages)?;
    if let Some(map) = map {
        packages.preview_setup(app, map)?;
    }
    packages.documents = contract::Manifest::read(app)?
        .host("macos")
        .contains_key("document");
    Ok(packages)
}

#[derive(Debug)]
pub enum MacWidgets {
    Own(WidgetFiles),
    Declared(crate::mac_widgets::MacWidgets),
}

fn widget_package(
    app: &Path,
    plan: &Plan,
    map: Option<&contract::SourceMap>,
    json: &Value,
) -> Result<Option<Box<MacWidgets>>, String> {
    let Some(value) = json.pointer("/host/macos/widgetBundle") else {
        // The host also accepts app.json without an app section. Only parse a
        // Contract manifest when the app declares widgets.
        let declared = if json.get("widgets").is_some() {
            crate::mac_widgets::select_mapped(app, plan, map)?
        } else {
            None
        };
        return Ok(declared.map(|widget| Box::new(MacWidgets::Declared(widget))));
    };
    let name = value
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or("Set /host/macos/widgetBundle to the Swift source folder.")?;
    let files =
        crate::build::widgets::own::sources(app, name, "macos").map_err(|e| e.to_string())?;
    Ok(Some(Box::new(MacWidgets::Own(files))))
}

impl Packages {
    /// Only a window running app.ts needs the Swift adapter and the Rust iterator.
    pub fn select_mac_streams(&mut self, archive: &mut crate::build::CoreArchivePlan) {
        self.script_streams &= archive.ibex_carrier;
        archive.script_streams = self.script_streams;
    }

    pub(super) fn select_mac_handlers(
        &mut self,
        app: &Path,
        plan: &Plan,
        map: Option<&contract::SourceMap>,
    ) -> Result<(), String> {
        let json = fs::read(app.join("app.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok());
        let Some(json) = json else { return Ok(()) };
        self.mac_viewers = local::permits_launch_file(&json);
        self.mac_widgets = widget_package(app, plan, map, &json)?;
        self.check_widget_scheme("protocol_handlers", self.routes.keys())
    }

    pub(super) fn check_widget_scheme<'a>(
        &self,
        field: &str,
        mut schemes: impl Iterator<Item = &'a String>,
    ) -> Result<(), String> {
        let declaration = match self.mac_widgets.as_deref() {
            Some(MacWidgets::Own(_)) => "host.macos.widgetBundle",
            Some(MacWidgets::Declared(_)) => "widgets",
            None => return Ok(()),
        };
        if schemes.any(|s| s.eq_ignore_ascii_case("exact3")) {
            return Err(format!(
                "The extension declared by {declaration} uses exact3. Choose another scheme in {field}."
            ));
        }
        Ok(())
    }

    pub fn declared_widgets(&self) -> Option<&crate::mac_widgets::MacWidgets> {
        match self.mac_widgets.as_deref()? {
            MacWidgets::Declared(widgets) => Some(widgets),
            MacWidgets::Own(_) => None,
        }
    }
}
