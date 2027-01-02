//! Addresses, files and saved text that the app hands to other apps.
use super::*;

impl<
        C: Calls,
        H: Http,
        const DATA: bool,
        const EDITS: bool,
        const ROUTES: bool,
        const SELECT: u32,
    > Host<C, H, DATA, EDITS, ROUTES, SELECT>
{
    #[cfg(feature = "web-links")]
    pub(super) fn browse(&self, address: &str) {
        if let Some(browse) = self.browse.as_ref().filter(|_| crate::web_address(address)) {
            browse(Launch::Web(address));
        }
    }

    #[cfg(feature = "web-links")]
    pub(super) fn open_url(&mut self, commands: &[(String, Vec<Value>)]) {
        let asked = commands.iter().find(|(name, _)| name == "openURL");
        if let Some(address) = asked.and_then(|(_, args)| args.first()?.as_str()) {
            #[cfg(all(feature = "desktop", feature = "web-links"))]
            if crate::web_address(address) {
                self.links.push(address.into());
            }
            self.browse(address);
        }
    }

    #[cfg(feature = "web-links")]
    pub(super) fn preview_file(&self, commands: &[(String, Vec<Value>)]) {
        let Some(launch) = &self.browse else { return };
        let Some((_, args)) = commands.iter().find(|(name, _)| name == "showFile") else {
            return;
        };
        if let [path, title] = args.as_slice() {
            if let Some(path) = path.as_str() {
                launch(Launch::File {
                    path,
                    title: title.as_str().unwrap_or_default(),
                });
            }
        }
    }

    /// Receive the first text save of a committed press. The embedding
    /// checks the grant, foreground window and chosen destination.
    #[cfg(feature = "text-export")]
    pub fn on_text_export(&mut self, export: impl Fn(&str, &str) + 'static) {
        self.export = Some(Box::new(export));
    }

    #[cfg(feature = "text-export")]
    pub(super) fn export_text(&self, commands: &[(String, Vec<Value>)]) {
        let Some(export) = &self.export else { return };
        let Some((_, args)) = commands.iter().find(|(name, _)| name == "saveFile") else {
            return;
        };
        if let [id, Value::Option(None), name, text] = args.as_slice() {
            if let (Some(_), Some(name), Some(text)) = (id.as_str(), name.as_str(), text.as_str()) {
                export(name, text);
            }
        }
    }
}
