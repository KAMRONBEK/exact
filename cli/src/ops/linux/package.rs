//! Packs an app for Debian and the systems made from it.
use super::{api, app_code, copy_fonts, copy_media};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

/// The package of `libasound.so.2`.
const ALSA: &str = "libasound2t64";

/// What the library of the app's canvases in `dir` needs: only the build tells whether a game in it
/// plays sound.
pub(super) fn canvas_dependency(dir: &Path) -> std::io::Result<Option<&'static str>> {
    let library = match fs::read(dir.join(api::surfaces::FILE)) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        library => library?,
    };
    let name = b"libasound.so.2\0";
    let sounds = library.windows(name.len()).any(|bytes| bytes == name);
    Ok(sounds.then_some(ALSA))
}

pub(super) fn debian_dependencies(app: &api::App, plan: &exact_plan::Plan, camera: bool) -> String {
    use exact_plan::{BindingKind, Opcode, StrId};
    let mut packages = vec!["libgtk-4-1 (>= 4.14)", "libc6 (>= 2.39)"];
    if exact_module_schema::local::answers_reminders(plan) {
        packages.push("xdg-desktop-portal (>= 1.20)");
    } else if camera || api::providers::reminders(plan) {
        packages.push("xdg-desktop-portal");
    }
    if camera {
        packages.extend([
            "gstreamer1.0-pipewire",
            "gstreamer1.0-plugins-base",
            "gstreamer1.0-plugins-good",
            "gstreamer1.0-plugins-bad",
        ]);
    }
    if api::videos::used(plan) || api::sounds::used(plan) {
        packages.extend([
            "libgstreamer-plugins-base1.0-0",
            "gstreamer1.0-plugins-base",
            "gstreamer1.0-plugins-good",
        ]);
    }
    if api::videos::used(plan) {
        packages.push("gstreamer1.0-libav");
        // It reads the segments of an HLS stream. The camera names it too.
        if api::videos::remote(plan) && !camera {
            packages.push("gstreamer1.0-plugins-bad");
        }
    }
    let world = app.world;
    let secure_source = plan.fetches.iter().any(|request| {
        let origin = plan.str(request.origin);
        origin.starts_with("https:") || origin.starts_with("wss://")
    });
    if app.provider(plan).app_http()
        || !app.data_actor.is_empty()
        || secure_source
        || app.images.secure()
        || api::videos::remote(plan)
        || app.app_code.as_ref().is_some_and(|code| code.http)
        || world.is_some_and(|world| world.descriptor().models)
        || api::surfaces::models(app)
    {
        packages.push("ca-certificates");
    }
    if app.app_code.as_ref().is_some_and(|code| code.http) {
        packages.push("libsoup-3.0-0");
    }
    if matches!(app.payload, Some(api::Payload::Account(_))) {
        packages.extend(["libsecret-1-0", "desktop-file-utils", "libglib2.0-bin"]);
    }
    if api::live::keeps_secrets(app)
        || !app.data_actor.is_empty()
        || app
            .app_code
            .as_ref()
            .is_some_and(|code| code.services.iter().any(|s| s == "secrets"))
    {
        if !packages.contains(&"libsecret-1-0") {
            packages.push("libsecret-1-0");
        }
    }
    if api::live::drawing(app).is_some() {
        packages.extend(["libvulkan1", "libgl1"]);
    }
    if api::iframe(plan) {
        packages.extend(["libwebkitgtk-6.0-4", "bubblewrap", "xdg-dbus-proxy"]);
    }
    if world.is_some() || app.surfaces.is_some() {
        packages.push("libvulkan1");
    }
    if world == Some(api::World::PlantLife) {
        packages.push(ALSA);
    }
    // GTK reads symbolic theme icons as SVG. A dynamic row can choose one at runtime.
    if plan.bindings.iter().any(|b| {
        b.kind == BindingKind::Prop
            && b.id == exact_schema::PropId::ImageSource as u16
            && exact_core_plan::direct(plan.code(b.expr), Opcode::Str)
                .is_none_or(|id| api::symbol(plan.str(StrId(id))).is_some())
    }) {
        packages.extend(["adwaita-icon-theme", "librsvg2-common"]);
    }
    packages.join(", ")
}

/// What the app can go without: a photo's place stays empty without a decoder, and a search of
/// the network is `unavailable` without Avahi.
pub(super) fn recommends(images: &api::Images, plan: &exact_plan::Plan) -> String {
    use exact_module_schema::local::{local_network, provider_interface};
    let mut packages = Vec::new();
    if images.photos() {
        packages.extend(["heif-gdk-pixbuf", "libheif-plugin-libde265"]);
    }
    let mut modules = plan.modules.iter();
    if modules.any(|m| provider_interface(plan.str(m.package)) == local_network::PACKAGE_ID) {
        packages.push("avahi-daemon");
    }
    if packages.is_empty() {
        return String::new();
    }
    format!("Recommends: {}\n", packages.join(", "))
}

pub(super) fn debian(
    dir: &Path,
    app: &api::App,
    version: &str,
    dependencies: &str,
    plan: &exact_plan::Plan,
) -> std::io::Result<PathBuf> {
    let activated = exact_module_schema::local::answers_reminders(plan);
    let temp = tempfile::tempdir_in(dir)?;
    let root = temp.path();
    let id = &app.id;
    let (name, category) = if app.world.is_some() {
        (format!("{} (Linux game trial)", app.name), "Game")
    } else {
        (app.name.clone(), "Utility")
    };
    let control = root.join("DEBIAN");
    let lib = root.join("usr/lib").join(id);
    let menu = root.join("usr/share/applications");
    for path in [&control, &lib, &menu] {
        fs::create_dir_all(path)?
    }
    let resources = app.world.map(api::World::files).unwrap_or_default();
    for file in ["app", "app.exact"].iter().chain(resources) {
        fs::copy(dir.join(file), lib.join(file))?;
    }
    copy_fonts(dir, plan, &lib)?;
    copy_media(dir, plan, &lib).map_err(std::io::Error::other)?;
    app_code::copy_libraries(dir, &lib, app.surfaces.is_some(), app.app_code.is_some())?;
    if dir.join("evolution.json").is_file() {
        fs::copy(dir.join("evolution.json"), lib.join("evolution.json"))?;
    }
    if api::live::receipt(app).is_some() && dir.join(api::live::FILE).is_file() {
        fs::copy(dir.join(api::live::FILE), lib.join(api::live::FILE))?;
    }
    let (details, comment) = if let Some(profile) = app.regions {
        fs::copy(dir.join("regions.json"), lib.join("regions.json"))?;
        let summary = profile.summary();
        (format!("\n {summary}"), format!("Comment={summary}\n"))
    } else {
        Default::default()
    };
    let recommended = recommends(&app.images, plan);
    fs::write(control.join("control"),format!("Package: {id}\nVersion: {version}\nArchitecture: amd64\nMaintainer: Exact Linux\nDepends: {dependencies}\n{recommended}Description: {name}{details}\n"))?;
    let handler = if activated {
        let services = root.join("usr/share/dbus-1/services");
        fs::create_dir_all(&services)?;
        fs::write(
            services.join(format!("{id}.service")),
            format!("[D-BUS Service]\nName={id}\nExec=/usr/lib/{id}/app --dbus\n"),
        )?;
        "\nDBusActivatable=true".into()
    } else if matches!(app.payload, Some(api::Payload::Account(_))) {
        format!(" %u\nMimeType=x-scheme-handler/{id};")
    } else {
        String::new()
    };
    fs::write(menu.join(format!("{id}.desktop")),format!("[Desktop Entry]\nType=Application\nName={name}\n{comment}Exec=/usr/lib/{id}/app{handler}\nTerminal=false\nCategories={category};\n"))?;
    if api::iframe(plan) {
        app_armor(root, id)?;
    }
    let has_bg_timers = app
        .app_code
        .as_ref()
        .is_some_and(|c| c.services.iter().any(|s| s == "background"));
    if has_bg_timers {
        app_code::systemd_timer_cleanup_scripts(root, &app.id)?;
    }
    #[cfg(unix)]
    share(
        root,
        &[
            lib.join("app"),
            lib.join(api::live::FILE),
            control.join("postinst"),
            control.join("prerm"),
        ],
    )?;
    let dest = dir.join(format!("{id}_{version}_amd64.deb"));
    let result = Command::new("dpkg-deb")
        .args(["--build", "--root-owner-group", "-Zgzip", "-z1"])
        .arg(root)
        .arg(&dest)
        .output()?;
    if !result.status.success() {
        return Err(std::io::Error::other(
            String::from_utf8_lossy(&result.stderr).into_owned(),
        ));
    }
    Ok(dest)
}

/// Lets every user read a package that was built under a strict umask.
#[cfg(unix)]
fn share(path: &Path, programs: &[PathBuf]) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let folder = path.is_dir();
    let runs = folder || programs.iter().any(|p| p == path);
    let mode = if runs { 0o755 } else { 0o644 };
    fs::set_permissions(path, fs::Permissions::from_mode(mode))?;
    if folder {
        for item in fs::read_dir(path)? {
            share(&item?.path(), programs)?;
        }
    }
    Ok(())
}

/// Let the app start the sandbox of WebKitGTK where AppArmor keeps user namespaces from programs
/// without a profile. The profile restricts nothing else (LLP 1231.000 D20).
fn app_armor(root: &Path, id: &str) -> std::io::Result<()> {
    let folder = root.join("etc/apparmor.d");
    fs::create_dir_all(&folder)?;
    let profile = format!(
        "abi <abi/4.0>,\ninclude <tunables/global>\n\nprofile {id} /usr/lib/{id}/app flags=(unconfined) {{\n  userns,\n}}\n"
    );
    fs::write(folder.join(id), profile)?;
    let control = root.join("DEBIAN");
    fs::write(control.join("conffiles"), format!("/etc/apparmor.d/{id}\n"))?;
    let load = control.join("postinst");
    // A system without AppArmor needs no profile, and the app installs where one does not load.
    let script = format!(
        "#!/bin/sh\nset -e\nif [ \"$1\" = configure ] && aa-enabled --quiet 2>/dev/null; then\n  apparmor_parser -r -T -W /etc/apparmor.d/{id} || true\nfi\n"
    );
    fs::write(&load, script)
}
