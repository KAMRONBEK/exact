use super::*;

/// Play takes the staged plan, DEX and library before APK signing (LLP 1265.000 D1).
pub fn check_play_input(stage: &Path) -> Result<()> {
    use crate::build::io;
    let (sdk, _) = crate::hybrid_sdk(false)?;
    let plan = crate::read_plan(&stage.join(HYBRID_PLAN))?;
    let dir = stage.join("dex");
    let mut dex = HashSet::new();
    for name in io(dex_files(&dir), "list staged DEX")? {
        let bytes = io(fs::read(dir.join(name)), "read staged DEX")?;
        game::collect_dex_classes(&bytes, &mut dex)?;
    }
    reject_if!(dex.contains(crate::app_code::DEV_CLASS) =>
        "Play cannot take an app that loads edited code");
    let kotlin = check_play_providers(stage, &dex)?;
    library::check_stage(stage, &plan, &dex, |entry| {
        let library = stage.join(entry);
        Ok([
            sdk.dynamic_section(&library, &format!("read {entry} dynamic section"))?,
            sdk.dynamic_exports(&library, &format!("read {entry} dynamic exports"))?,
        ])
    })?;
    let receipt = stage.join(KEEP);
    let receipt = receipt
        .exists()
        .then(|| io(fs::read(&receipt), "read ExactKeep.json"))
        .transpose()?;
    assets::check_stage(
        stage,
        receipt.as_deref(),
        kotlin.as_ref().map(|k| &k.assets),
    )?;
    native::check_stage(
        stage,
        receipt.as_deref(),
        kotlin.as_ref().map(|k| &k.natives),
        |name, _| sdk.dynamic_section(&stage.join(name), &format!("read {name} dynamic section")),
    )?;
    let hybrid_lib = if stage.join(HYBRID_LIB).is_file() {
        stage.join(HYBRID_LIB)
    } else {
        stage.join("lib/armeabi-v7a/libexact_android.so")
    };
    jni::product(&plan, false, &dex, &dynamic_symbols(&sdk, &hybrid_lib)?)
}

pub(crate) fn check_play_providers(
    stage: &Path,
    dex: &HashSet<String>,
) -> Result<Option<crate::app_code_aars::KotlinAarsReceipt>> {
    let mut services = native_views::Services::new();
    let dir = stage.join(native_views::SERVICES);
    if dir.try_exists().map_err(|e| e.to_string())? {
        for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
            let path = entry.map_err(|e| e.to_string())?.path();
            let service = path
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or("Invalid service name")?;
            let data = fs::read(&path).map_err(|e| e.to_string())?;
            descriptor_entry(&mut services, service, &data)?;
        }
    }
    let read = |name: &str| match fs::read(stage.join(name)) {
        Ok(data) => Ok(Some(data)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("Cannot read {name}: {e}")),
    };
    let components: Option<[u8; 32]> = read("component-digest")?
        .map(|data| {
            data.try_into()
                .map_err(|_| "Invalid Android component digest")
        })
        .transpose()?;
    let modules = read(MODULES)?;
    let release = modules.as_deref().map(module_release).transpose()?;
    check_launch(dex, release.as_ref())?;
    let kotlin = crate::app_code_aars::parse_receipt(
        read(crate::app_code_aars::RECEIPT_ASSET)?.as_deref(),
        None,
        dex,
    )?;
    if let Some(receipt) = &kotlin {
        reject_if!(receipt.module_components != components =>
            "Android module components disagree with ExactKotlinAars.json.");
        crate::app_code_aars::subtract_services(dex, &mut services, receipt)?;
    }
    native_views::check_release_class(
        dex,
        modules.as_deref(),
        read(INVENTORY)?.as_deref(),
        read(NOTICES)?.map(|data| Sha256::digest(data).into()),
        components,
        &services,
        read(KEEP)?.as_deref(),
    )?;
    Ok(kotlin)
}
