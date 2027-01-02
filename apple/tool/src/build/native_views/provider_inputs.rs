//! Prepare every binding before Swift can reject a provider.
use super::*;

pub fn fixture(app: &Path, module: &str, function: &str) -> Result<PathBuf, String> {
    let dir = exact_module_schema::local::linked::module(app, module, None)?;
    let path = dir.join("previews").join(format!("{function}.swift"));
    let fail = |e: std::io::Error| format!("Preview setup {}: {e}", path.display());
    let source = path.canonicalize().map_err(fail)?;
    let previews = dir.canonicalize().map_err(fail)?.join("previews");
    // Snapshot the resolved file under the app's spelling of a linked module.
    let relative = source.strip_prefix(previews).map_err(|_| {
        format!("Keep preview setup {module}/{function} inside modules/{module}/previews.")
    })?;
    Ok(dir.join("previews").join(relative))
}

impl Packages {
    pub(in crate::build) fn preview_setup(
        &mut self,
        app: &Path,
        map: &contract::SourceMap,
    ) -> Result<(), String> {
        let Some(setup) = map
            .preview_setup()
            .and_then(contract::previews::memory_setup)
        else {
            return Ok(());
        };
        let (module, function) = setup.split_once('/').expect("validated preview setup");
        let package = format!("local/{module}");
        let location = map.preview_setup_location().unwrap();
        let name = self.swift_adapter(&package)
            .map_err(|_| format!("{location}: Call a Swift provider from {package} in this preview or remove setup."))?.to_owned();
        let provider = self
            .providers
            .iter_mut()
            .find(|p| p.module == name)
            .unwrap();
        let source = fixture(app, module, function).map_err(|why| format!("{location}: {why}"))?;
        provider.sources.push(source);
        provider.bindings.push_str(
            &include_str!("../../../../native-views/PreviewDatabase.swift")
                .replace("PROVIDER", &codegen::swift_provider(&name))
                .replace("SEED", function),
        );
        self.start
            .insert_str(0, &format!("  start({name}Provider())\n"));
        self.preview_database = Some(name);
        Ok(())
    }

    /// A test can import only a Swift provider the app would link.
    pub fn swift_adapter(&self, package: &str) -> Result<&str, String> {
        let provider = self
            .providers
            .iter()
            .find(|p| p.package == package)
            .ok_or_else(|| format!("{package} is not selected. Use it in the Mac app first."))?;
        if !self
            .operations
            .iter()
            .any(|op| op.module == provider.module)
        {
            return Err(format!(
                "Choose a Swift module with calls. {package} has no Swift call adapter."
            ));
        }
        Ok(&provider.module)
    }

    pub(super) fn provider_inputs(
        &self,
        ctx: &Build<'_>,
        mode: Composition<'_>,
        search: &[String],
        plugin_inputs: &str,
    ) -> Result<Vec<(&Provider, Vec<PathBuf>)>, String> {
        let mut inputs = Vec::with_capacity(self.providers.len());
        for provider in &self.providers {
            let name = &provider.module;
            let glue = ctx.out.join(format!("{name}Bindings.swift"));
            let fallback = if local::app_owned(&provider.package)
                && self.preview_database.as_ref() != Some(name)
            {
                "\nimport ExactAppModules\nextension ExactModuleContext { var previewDatabase: OpaquePointer? { nil } }\n"
            } else {
                ""
            };
            fs::write(
                &glue,
                format!("{}{fallback}{plugin_inputs}", provider.bindings),
            )
            .map_err(|e| e.to_string())?;
            let mut files = provider.sources.clone();
            if provider.package == local::MAPS && files.iter().any(|p| p.ends_with("MapUser.swift"))
            {
                for file in &mut files {
                    let name = file.file_name().unwrap().to_string_lossy();
                    if let Some(source) = local::maps::under_user(&name) {
                        *file = ctx.out.join(&*name);
                        fs::write(file, source).map_err(|e| e.to_string())?;
                    }
                }
            }
            files.push(glue);
            inputs.push((provider, files));
        }
        #[cfg(target_os = "macos")]
        if let Some(dir) = self.editor.as_deref() {
            editor::export(dir, ctx, mode, self, search)?;
        }
        #[cfg(not(target_os = "macos"))]
        let _ = (mode, search);
        Ok(inputs)
    }
}

impl Provider {
    pub(super) fn compiler_flags(
        &self,
        ctx: &Build<'_>,
        flags: &[String],
    ) -> Result<Vec<String>, String> {
        let mut options = flags.to_vec();
        if ctx.sdk_name != "macosx" && local::app_owned(&self.package) {
            crate::build::widgets::collect_shortcuts(
                ctx.out,
                &self.module,
                &self.sources,
                &mut options,
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(options)
    }
}
