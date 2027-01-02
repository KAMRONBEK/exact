use super::*;
pub use contract::uses_image_data;
use contract_types::url::RASTER_DATA_IMAGE_PREFIXES;
use exact_core_plan::BindingKey;
use exact_schema::StyleId;

pub fn menu_picture_swift(selected: bool) -> &'static str {
    if selected {
        include_str!("../../../scene/MenuPicture.swift")
    } else {
        "let menuPicturesLinked = false\n\
         @inline(__always) func menuPicture(_: AnyObject, _: String, pixels: CGFloat) -> CGImage? { nil }\n"
    }
}

/// Generate both Apple loaders from the same headers as Contract admission.
pub fn image_loader_swift(data: bool, cache_only: bool) -> String {
    image_readers(data, cache_only, false)
}

pub fn image_readers(data: bool, cache_only: bool, pictures: bool) -> String {
    // Erase the AppKit flight discriminator and UIKit waiter rank in ordinary image builds.
    let (test, field) = if cache_only {
        (
            "kind == 3",
            "let value: T?\n  init(_ value: T?) { self.value = value }",
        )
    } else {
        ("false", "var value: T? { nil }\n  init(_ value: T?) {}")
    };
    format!(
        "@inline(__always) func cacheOnlyImage(_ kind: UInt32) -> Bool {{ {test} }}\n\
         struct CacheOnlyField<T: Hashable>: Hashable {{\n  {field}\n}}\n{}",
        image_data_swift(data)
    ) + if pictures {
        ""
    } else {
        "struct PictureSource {
  init(name: String) {}
  var name: String { \"\" }
}
struct SourcePictures {
  func read(_: String) -> Data? { nil }
  func expired(_: String) -> Bool { false }
  func onRelease<K: Hashable>(_: String, _: K, _: (() -> Void)?) {}
}
"
    }
}

#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PictureCache {
    account: Option<String>,
    sources: Vec<String>,
    #[serde(skip)]
    secret: String,
}

impl PictureCache {
    pub(crate) const LOCAL_IOS: &str = "Remove host.ios.pictureCache from this collection. It needs an account partition or an app without a collection.";

    pub(crate) fn check_ios(
        &self,
        plan: &exact_plan::Plan,
        is_origin: bool,
        account: bool,
    ) -> std::result::Result<(), String> {
        if is_origin && !account {
            return Err(Self::LOCAL_IOS.into());
        }
        self.check(plan, account)
    }

    pub fn read(
        manifest: &serde_json::Value,
        host: &str,
    ) -> std::result::Result<Option<Self>, String> {
        let Some(raw) = manifest["host"][host].get("pictureCache") else {
            return Ok(None);
        };
        if manifest["app"]["id"].as_str().is_none_or(str::is_empty) {
            return Err(format!("Set a unique app.id for host.{host}.pictureCache."));
        }
        let mut setting: Self = serde::Deserialize::deserialize(raw)
            .map_err(|why| format!("host.{host}.pictureCache: {why}"))?;
        setting.secret = manifest["auth"]["secret"]
            .as_str()
            .unwrap_or_default()
            .into();
        Ok(Some(setting))
    }

    pub fn check(&self, plan: &exact_plan::Plan, signed: bool) -> std::result::Result<(), String> {
        if signed {
            if self.account.is_some() {
                return Err(
                    "Remove pictureCache.account. The account partition supplies the signed-in ID."
                        .into(),
                );
            }
            exact_core_plan::picture_cache::check_partition(plan, &self.sources, &self.secret)
        } else {
            exact_core_plan::picture_cache::check(
                plan,
                self.account.as_deref().unwrap_or(""),
                &self.sources,
            )
            .map(drop)
        }
    }

    fn link(&self, header: &mut String, swift: &mut String, mac: bool, account: bool) {
        *header += "void exact_request_picture_source(const void *, void *, void (*)(void *, const uint8_t *, size_t, bool, uint64_t));\n";
        let owner = if account {
            "AccountOriginCarrier"
        } else {
            "URLCarrier"
        };
        let observe = if account {
            "entries.keptPictures.observeLogin"
        } else {
            "keptPictures.observe"
        };
        if !mac {
            if account {
                *swift += include_str!("../../../transport/KeptPictures.swift");
            } else {
                *swift += "import ExactTransport\n";
            }
        }
        let state = self.account.as_deref().unwrap_or("");
        let sources = &self.sources;
        *swift += &format!(
            r#"
@_cdecl("exact_picture_state")
func pictureState(_ length: UnsafeMutablePointer<Int>) -> UnsafePointer<UInt8> {{
  let name: StaticString = {state:?}
  length.pointee = name.utf8CodeUnitCount
  return name.utf8Start
}}
@_cdecl("exact_picture_observe")
func observePictures(_ context: UnsafeMutableRawPointer, _ bytes: UnsafePointer<UInt8>, _ count: Int, _ version: UInt64, _ clear: Bool) {{
  let owner = Unmanaged<{owner}>.fromOpaque(context).takeUnretainedValue()
  owner.{observe}(Data(bytes: bytes, count: count), version: version, clear: clear)
}}
func keptSourcePictures() -> KeptPictures {{
  KeptPictures(sources: {sources:?}) {{ request, context, read in
    exact_request_picture_source(request, context, read)
  }}
}}
"#
        );
    }
}

/// Select the same ImageIO reader on both hosts, including for a resource whose
/// view reads only its dimensions.
pub fn link_source_pictures(
    header: &mut String,
    swift: &mut String,
    mac: bool,
    images: bool,
    account: bool,
    cache: Option<&PictureCache>,
) {
    *header += "bool exact_request_picture(const void *, void *, void (*)(void *));\n";
    if !images {
        *swift += include_str!("../../../image-pipeline/ImagePixels.swift");
    }
    *swift += include_str!("../../../image-pipeline/SourcePictures.swift");
    if let Some(cache) = cache {
        cache.link(header, swift, mac, account);
    }
    let loader = if mac {
        "macWindowImages(host).loader"
    } else {
        "host.imageLoader"
    };
    if account {
        *swift += r#"func linkAccountPictures(_ entries: inout AccountOriginEntries) {
  let store = SourcePictures()
  entries.picture = store.receive
"#;
        if cache.is_some() {
            *swift += "  entries.keptPictures = keptSourcePictures()\n";
        }
        if images {
            *swift += &format!("  entries.showPictures = {{ view in if let host = view as? SessionView {{ {loader}.pictures = store }} }}\n");
        }
        *swift += "}\n";
    } else {
        let transport = if mac {
            "MacTransportHost"
        } else {
            "TransportOwner"
        };
        let store = if images {
            format!("{loader}.pictures")
        } else {
            "SourcePictures()".into()
        };
        let keep = if cache.is_some() {
            "\n  owner.carrier.keptPictures = keptSourcePictures()\n"
        } else {
            ""
        };
        *swift += &format!("func linkSourcePictures(_ host: SessionView, _ owner: {transport}) {{ owner.carrier.picture = {store}.receive{keep} }}\n");
    }
}

fn image_data_swift(enabled: bool) -> String {
    if !enabled {
        return "import Foundation\nimport ImageIO\n\
                @inline(__always) func imageDataHeader(_: String) -> (String, Substring.UTF8View)? { nil }\n\
                @inline(__always) func imageDataURL(_: String, limit: Int, capture: (Data) -> Void = { _ in }) throws -> CGImageSource? { nil }\n".into();
    }
    format!(
        "extension ImagePixels {{\n  static let dataHeaders = {RASTER_DATA_IMAGE_PREFIXES:?}\n  static let headerLimit = {}\n}}\n{}",
        RASTER_DATA_IMAGE_PREFIXES.iter().map(|h| h.len()).max().unwrap(),
        include_str!("../../../image-pipeline/ImageData.swift")
    )
}

/// An atom's icon can be a picture that only a running app names.
pub fn uses_images(plan: &exact_plan::Plan) -> bool {
    selection::native(plan, "Image")
        || exact_core_plan::atom_faces(plan)
        || exact_core_plan::native_tables::video_poster(plan)
}

pub fn uses_release_pictures(plan: &exact_plan::Plan) -> bool {
    page_pictures(plan).needed()
}

pub(super) use exact_delivery::prepare::IOS_PICTURES as PICTURES;
const READERS: [(&str, fn(&exact_plan::Plan) -> Pictures); 2] = [
    (PICTURES, page_pictures),
    (exact_delivery::prepare::IOS_RELEASE_ICONS, icon_pictures),
];

pub(super) fn picture_readers(
    plan: &exact_plan::Plan,
    include: bool,
) -> impl Iterator<Item = String> + '_ {
    READERS
        .into_iter()
        .filter_map(move |(name, sources)| (include && sources(plan).needed()).then(|| name.into()))
}

pub fn check_pictures(
    plan: &exact_plan::Plan,
    manifest: &exact_delivery::BundleManifest,
    prefix: &exact_delivery::prepare::AssetPrefix<'_>,
) -> std::result::Result<(), String> {
    use exact_delivery::prepare::{MAC_PICTURES, MAC_TARGET};
    let mac = [(
        MAC_PICTURES,
        page_pictures as fn(&exact_plan::Plan) -> Pictures,
    )];
    let (host, readers) = if manifest.target == MAC_TARGET {
        ("Mac", mac.as_slice())
    } else {
        ("iOS", READERS.as_slice())
    };
    for &(cap, sources) in readers {
        if !manifest.linked_capabilities.contains(cap) {
            if let Some(name) = sources(plan).supplied(manifest, prefix)? {
                return Err(format!("The update brings {name}. Both the installed {host} build and the update need {cap}. Ship a build with the release picture reader."));
            }
        }
    }
    Ok(())
}

/// Closed sources select their own files. Only an open source needs a format check.
#[derive(Default)]
struct Pictures {
    names: std::collections::BTreeSet<String>,
    prefixes: std::collections::BTreeSet<String>,
    tab_prefixes: std::collections::BTreeSet<String>,
}

fn picture_path(source: &str) -> String {
    source
        .split('/')
        .filter(|part| !matches!(*part, "" | "."))
        .collect::<Vec<_>>()
        .join("/")
}

fn add_prefix(prefixes: &mut std::collections::BTreeSet<String>, start: &str) {
    if "assets/".starts_with(start) || start.starts_with("assets/") {
        prefixes.insert(start.to_owned());
    }
}

fn page_pictures(plan: &exact_plan::Plan) -> Pictures {
    let mut pictures = Pictures::default();
    for node in plan.nodes.iter() {
        for binding in exact_core_plan::node_bindings(plan, &node) {
            contract::visit_image_source(plan, binding, node.arm, &|_| true, |s, prefix| {
                let mut path = picture_path(s);
                if prefix {
                    if s.ends_with('/') && !path.is_empty() {
                        path.push('/');
                    }
                    add_prefix(&mut pictures.prefixes, &path);
                } else {
                    pictures.add(&path);
                }
            });
        }
    }
    pictures
}

fn icon_pictures(plan: &exact_plan::Plan) -> Pictures {
    use exact_core_plan::native_tables::bundled_tab_icon;
    let mut pictures = Pictures::default();
    selection::visit_menu_pictures(plan, |binding, arm, calls| {
        contract::visit_image_source(plan, binding, arm, calls, |s, prefix| {
            if prefix {
                add_prefix(&mut pictures.prefixes, s);
            } else if !s.contains(['%', '\\']) && !s.split('/').any(|part| matches!(part, "" | "."))
            {
                pictures.add(s);
            }
        });
    });
    visit_tab_icons(plan, |s, prefix| {
        if prefix {
            add_prefix(&mut pictures.tab_prefixes, s);
        } else if bundled_tab_icon(s) {
            pictures.add(s);
        }
    });
    pictures
}

/// Visits each whole icon of the native tabs, and the literal start of each open one.
fn visit_tab_icons(plan: &exact_plan::Plan, mut visit: impl FnMut(&str, bool)) {
    let mut cache = exact_core_plan::ComponentCache::default();
    let mounts: exact_core_plan::Mounts = exact_core_plan::Mounts::new(plan, &mut cache);
    mounts.visit_native_tab_icons(|binding, arm, source| match source {
        Some(path) => visit(path, false),
        None => contract::visit_image_source(plan, binding, arm, &|_| true, &mut visit),
    });
}

/// An open icon needs the remote reader only if its literal start leaves room for an address.
pub(super) fn remote_tab_icons(plan: &exact_plan::Plan) -> bool {
    let mut remote = false;
    visit_tab_icons(plan, |s, prefix| {
        remote |= if prefix {
            "https://".starts_with(s) || s.starts_with("https://")
        } else {
            exact_core_plan::native_tables::remote_tab_icon(s)
        };
    });
    remote
}

impl Pictures {
    fn add(&mut self, path: &str) {
        if !path.starts_with("assets/") || path.split('/').any(|part| part == "..") {
            return;
        }
        if path.to_ascii_lowercase().ends_with(".svg") {
            for suffix in [".3x.png", ".png"] {
                self.names.insert(format!("ExactImages/{path}{suffix}"));
            }
        }
        self.names.insert(path.to_owned());
    }

    fn needed(&self) -> bool {
        !self.prefixes.is_empty() || !self.tab_prefixes.is_empty() || !self.names.is_empty()
    }

    fn selects<E>(
        &self,
        name: &str,
        prefix: impl FnOnce() -> std::result::Result<Vec<u8>, E>,
    ) -> std::result::Result<bool, E> {
        let source = name.strip_prefix("ExactImages/").unwrap_or(name);
        Ok(self.names.contains(name)
            || self.tab_prefixes.iter().any(|p| name.starts_with(p))
                && exact_core_plan::native_tables::bundled_tab_icon(name)
            || self.prefixes.iter().any(|p| source.starts_with(p))
                && (picture_name(name) || name.starts_with("assets/") && picture_bytes(&prefix()?)))
    }

    fn supplied<'a>(
        &self,
        manifest: &'a exact_delivery::BundleManifest,
        prefix: &exact_delivery::prepare::AssetPrefix<'_>,
    ) -> std::result::Result<Option<&'a str>, String> {
        for (name, blob) in &manifest.assets {
            if self.selects(name, || prefix(*blob))? {
                return Ok(Some(name));
            }
        }
        Ok(None)
    }
}

/// Check source files only for readers missing from the archived executable.
pub fn check_ios_source_pictures(
    app: &Path,
    plan: &exact_plan::Plan,
    bundle: &Path,
    installed: &exact_delivery::DeliveryBootstrap,
) -> Result<()> {
    let omitted = contract::Manifest::read(app)?.omitted_assets(app, "ios")?;
    for (reader, select) in READERS {
        if !installed.linked_capabilities.contains(reader) {
            visit_files(app, select(plan), |name, blob| {
                if !omitted.contains(name)
                    && !exact_delivery::prepare::bundled_picture(bundle, name, blob)
                {
                    return Err(Failure::check(format!(
                        "The update brings {name}. Ship an iOS build with {reader}."
                    )));
                }
                Ok(())
            })?;
        }
    }
    Ok(())
}

pub(super) fn record_pictures(
    bundle: &Path,
    plan: &exact_plan::Plan,
    files: &mut BTreeMap<String, exact_delivery::Blob>,
) -> Result<()> {
    visit_files(bundle, page_pictures(plan), |name, blob| {
        files.insert(name.into(), blob);
        Ok(())
    })
}

/// A plan and a manifest name files with `/` on every host.
fn asset_name(path: &str, separator: char) -> String {
    path.replace(separator, "/")
}

fn visit_files(
    bundle: &Path,
    pictures: Pictures,
    mut visit: impl FnMut(&str, exact_delivery::Blob) -> Result<()>,
) -> Result<()> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    if !pictures.needed() {
        return Ok(());
    }
    let mut folders = vec![bundle.join("assets"), bundle.join("ExactImages/assets")];
    while let Some(dir) = folders.pop() {
        if !dir.try_exists()? {
            continue;
        }
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let path = entry.path();
            if kind.is_dir() {
                folders.push(path);
                continue;
            }
            let name = path
                .strip_prefix(bundle)
                .unwrap()
                .to_str()
                .ok_or("Picture name is not UTF-8")?;
            let name = &asset_name(name, std::path::MAIN_SEPARATOR);
            let prefix = || -> std::io::Result<Vec<u8>> {
                let mut bytes = Vec::new();
                fs::File::open(&path)?.take(32).read_to_end(&mut bytes)?;
                Ok(bytes)
            };
            if !kind.is_file() || !pictures.selects(name, prefix)? {
                continue;
            }
            let mut file = fs::File::open(&path)?;
            let mut digest = Sha256::new();
            let bytes = std::io::copy(&mut file, &mut digest)?;
            let sha256 = digest.finalize().into();
            visit(name, exact_delivery::Blob { bytes, sha256 })?;
        }
    }
    Ok(())
}

fn picture_bytes(bytes: &[u8]) -> bool {
    matches!(
        bytes,
        [137, b'P', b'N', b'G', 13, 10, 26, 10, ..]
            | [255, 216, 255, ..]
            | [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', ..]
            | [b'B', b'M', ..]
            | [b'I', b'I', 42, 0, ..]
            | [b'M', b'M', 0, 42, ..]
            | [0, 0, 1, 0, ..]
            | [0, 0, 0, 12, b'j', b'P', 32, 32, 13, 10, 135, 10, ..]
    ) || bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP")
        || bytes.get(4..8) == Some(b"ftyp")
            && matches!(
                bytes.get(8..12),
                Some(b"heic" | b"heix" | b"hevc" | b"hevx" | b"mif1" | b"msf1" | b"avif" | b"avis")
            )
}

fn picture_name(path: &str) -> bool {
    const EXTENSIONS: &[&str] = &[
        "png", "jpg", "jpeg", "gif", "webp", "svg", "heic", "heif", "avif", "tiff", "tif", "bmp",
        "ico", "jp2", "apng",
    ];
    if path.starts_with("ExactImages/assets/") {
        let path = path.to_ascii_lowercase();
        return path.ends_with(".svg.png") || path.ends_with(".svg.3x.png");
    }
    path.starts_with("assets/")
        && path.rsplit_once('.').is_some_and(|(_, ext)| {
            EXTENSIONS
                .iter()
                .any(|image| ext.eq_ignore_ascii_case(image))
        })
}

pub fn emit_edges(
    boxes: bool,
    images: bool,
    companion: bool,
    header: &mut String,
    swift: &mut String,
) {
    if boxes || images {
        *swift += include_str!("../../../image-pipeline/EdgeBands.swift");
    }
    if images {
        *swift += include_str!("../../../image-pipeline/ImageEdges.swift");
    }
    if !boxes {
        return;
    }
    let prefix = if companion { "exact_images_" } else { "exact_" };
    *header += &format!("uint32_t {prefix}snapshot_box_edges(const void *, uint32_t);\n");
    if companion {
        *swift += "let exact_snapshot_box_edges = exact_images_snapshot_box_edges\n";
    }
    *swift += r#"
func boxEdges(_ scene: Snapshot, _ id: UInt32) -> UInt32 {
  if #available(iOS 26, tvOS 26, visionOS 26, macOS 26, *) {
    return exact_snapshot_box_edges(scene.raw, id)
  }
  return 0
}

"#;
    *swift += include_str!("../../../image-pipeline/BoxEdges.swift");
}

pub(super) fn uses_symbol_paint(plan: &exact_plan::Plan) -> bool {
    use StyleId::*;
    plan.bindings
        .iter()
        .any(|b| matches!(b.style_id(), Some(SymbolRendering | TextColor | TintColor)))
}

pub(super) fn uses_edges(plan: &exact_plan::Plan) -> bool {
    selection::image_edges(plan)
}

impl swift_hooks::SwiftHooks {
    pub(super) fn link_source_pictures(
        &self,
        header: &mut String,
        swift: &mut String,
        account: bool,
    ) {
        if self.source_pictures {
            link_source_pictures(
                header,
                swift,
                false,
                self.images,
                account,
                self.picture_cache.as_ref(),
            );
        }
    }

    pub(super) fn needs_app_files(&self, config: &CoreArchivePlan) -> bool {
        self.images
            || self.video
            || self.canvas_capture
            || config.playback.audio
            || config.uikit.show_file
            || config.share_files
            || self.app_upload
            || self.app_download
            || self.drag_files
    }

    pub(super) fn attach_image_sources(
        &self,
        sources: &mut Vec<PathBuf>,
        config: &CoreArchivePlan,
    ) {
        sources.swift(self.needs_app_files(config), "image-pipeline/ExactAppFiles");
        if !self.images {
            return;
        }
        sources.group("swift", &["ImageLoader", "ImageView", "ImageHost"]);
        sources.group(
            "image-pipeline",
            &["ImageDecodeScheduler", "ImageDiskCache", "ImagePixels"],
        );
        sources.swift(self.image_events.any(), "swift/ImageLoad");
    }

    pub(super) fn link_images(
        &self,
        config: &CoreArchivePlan,
        admission: bool,
        account_images: bool,
        header: &mut String,
        registry: &mut String,
    ) -> Result<()> {
        if self.image_fade {
            emit_image_fade(self.image_companion, header, registry);
        }
        if self.image_events.any() {
            *registry += load_size_swift(config.load_sizes);
        }
        if account_images {
            *header += "bool exact_account_view_image_sizes(void *, const ExactSceneNaturalImageSize *, size_t, const uint8_t *, size_t);\n";
            *registry += core_product::CORE_IMAGE_SHIMS;
            *registry += "let exact_images_sizes = exact_account_view_image_sizes\n";
        }
        if self.image_companion {
            let (image_header, mut image_swift) = image_api_from(
                SESSION_HEADER,
                admission,
                config.modal_panels,
                config.shared_labels,
                config.backdrop_colour,
                config.platform_paint,
            )?;
            if config.uniform {
                // The renderer calls this from C, for which an untyped alias is a closure.
                let rows = "let exact_revision_rows";
                image_swift = image_swift.replace(rows, &format!("{rows}: {ROWS}"));
            }
            *header += &image_header;
            *registry += &image_swift;
        }
        emit_edges(
            config.box_edges,
            self.image_edges,
            self.image_companion,
            header,
            registry,
        );
        Ok(())
    }

    pub(super) fn select_image_readers(&mut self, plan: &exact_plan::Plan, reloadable: bool) {
        self.release_pictures = self.images && uses_release_pictures(plan);
        self.image_data = self.images && (reloadable || uses_image_data(plan));
        self.image_fade = self.images && (reloadable || exact_core_plan::image_fade(plan));
        self.image_cache_only =
            self.images && (reloadable || contract::cache_only_image(plan).is_some());
        self.image_edges = self.images && (reloadable || uses_edges(plan));
        self.button_symbols =
            self.images && self.button && (reloadable || selection::button_symbols(plan));
        self.symbol_modes = self.images && (reloadable || selection::symbol_modes(plan));
        self.symbol_paint = self.symbol_modes || self.images && uses_symbol_paint(plan);
        self.symbol_value = self.images && (reloadable || selection::symbol_value(plan));
        self.symbol_scale = self.images && (reloadable || selection::symbol_scale(plan));
        self.symbol_replace = self.images && (reloadable || selection::symbol_replace(plan));
    }
}

impl core_product::Selected {
    pub(super) fn image_readers(
        &self,
        plan: &exact_plan::Plan,
        resident: bool,
        canvas: Option<canvas::Configuration>,
    ) -> (bool, bool, ImageEvents) {
        let shared = resident || self.is_dynamic_core();
        let images = canvas.map_or_else(|| shared || uses_images(plan), |c| c.images);
        let control_hit = images && (shared || selection::image_control_hit(plan));
        let events = ImageEvents::select(plan, images, shared && canvas.is_none());
        (images, control_hit, events)
    }
}

/// Select the callbacks separately. An app that handles only failures
/// should not queue a native event for every decoded image.
#[derive(Clone, Copy, Debug, Default)]
pub struct ImageEvents {
    pub load: bool,
    pub error: bool,
}

impl ImageEvents {
    pub fn select(plan: &exact_plan::Plan, images: bool, all: bool) -> Self {
        if !images || all {
            return Self {
                load: images,
                error: images,
            };
        }
        let mut hooks = Self::default();
        for node in plan
            .nodes
            .iter()
            .filter(|n| n.node_type == exact_schema::NodeType::Image as u8)
        {
            for id in node.handlers.iter() {
                let event = plan.handler(id).event;
                hooks.load |= event == EventKind::Load;
                hooks.error |= event == EventKind::Error;
            }
        }
        hooks
    }

    pub fn any(self) -> bool {
        self.load || self.error
    }

    pub fn emit(self, out: &mut String) {
        crate::swift_sources! {out;
            self.any() => [IMAGE_LOAD_HOOKS];
            self.load => [IMAGE_LOADED];
            self.error => [IMAGE_FAILED];
        }
    }
}

/// Only a plan that reads the size stores it while a result waits for its turn.
pub fn load_size_swift(enabled: bool) -> &'static str {
    if enabled {
        r#"struct ImageLoadResult {
  let event: SceneNativeEvent
  let size: CGSize?
  init(_ event: SceneNativeEvent, _ size: CGSize?) {
    self.event = event
    self.size = size
  }
  var value: String { size.map { "\($0.width),\($0.height)" } ?? "" }
}
"#
    } else {
        r#"typealias ImageLoadResult = SceneNativeEvent
extension SceneNativeEvent {
  init(_ event: SceneNativeEvent, _: CGSize?) { self = event }
  var event: SceneNativeEvent { self }
  var value: String { "" }
}
"#
    }
}

/// Whether a plan needs the image result coordinator.
pub fn plan_uses_image_load(plan: &exact_plan::Plan) -> bool {
    ImageEvents::select(plan, true, false).any()
}

const IMAGE_LOAD_HOOKS: &str = "\
@MainActor @inline(__always) func syncImageLoadSourceHook(_ view: SessionView, _ id: UInt32, _ generation: UInt32, _ kind: UInt32, _ source: String) { ImageLoadHost.syncSource(view, id: id, generation: generation, kind: kind, source: source) }
@MainActor @inline(__always) func resetImageLoadHook(_ view: SessionView, _ id: UInt32) { ImageLoadHost.reset(view, id: id) }
@MainActor @inline(__always) func resumeImageLoadHost(_ view: SessionView) { ImageLoadHost.resume(view) }
@MainActor @inline(__always) func closeImageLoadHost(_ view: SessionView) { ImageLoadHost.detach(from: view) }
";
const IMAGE_LOADED: &str = "\
@MainActor @inline(__always) func notifyImageLoadedHook(_ view: SessionView, _ id: UInt32, _ generation: UInt32, _ kind: UInt32, _ source: String, _ imageView: UIView?, _ size: CGSize) { ImageLoadHost.notify(view, id: id, generation: generation, kind: kind, source: source, view: imageView, result: ImageLoadResult(.load, size)) }
";
const IMAGE_FAILED: &str = "\
@MainActor @inline(__always) func notifyImageFailedHook(_ view: SessionView, _ id: UInt32, _ generation: UInt32, _ kind: UInt32, _ source: String, _ imageView: UIView?) { ImageLoadHost.notify(view, id: id, generation: generation, kind: kind, source: source, view: imageView, result: ImageLoadResult(.imageerror, nil)) }
";

pub(super) fn refresh_assets(
    bundle: &Path,
    app_dir: &Path,
    (plan, map): (&exact_plan::Plan, &contract::SourceMap),
    copy: bool,
) -> Result<()> {
    let assets = bundle.join("assets");
    for dir in [&assets, &bundle.join("ExactImages")] {
        if dir.is_dir() {
            fs::remove_dir_all(dir)?;
        }
    }
    if copy && app_dir.join("assets").is_dir() {
        copy_assets(&app_dir.join("assets"), &assets)?;
        contract::Manifest::read(app_dir)?.omit_assets(app_dir, "ios", bundle, plan)?;
        exact_apple_stamp::stamp::bake_svg_images(bundle, plan, map)
            .map_err(|e| Failure::check(e.to_string()))?;
    }
    Ok(())
}

const ROWS: &str =
    "@convention(c) (UnsafeRawPointer?, UInt32, UnsafeMutablePointer<Int>?) -> UnsafeRawPointer?";
const SESSION_HEADER: &str = include_str!("../../../include/Session.h");

/// The image consumer has the same C surface, selected by its generated host registry.
#[cfg(test)]
pub(super) fn image_api(admission: bool, modal_panels: bool) -> Result<(String, String)> {
    image_api_from(SESSION_HEADER, admission, modal_panels, false, false, false)
}
fn image_api_from(
    source: &str,
    admission: bool,
    modal_panels: bool,
    shared_labels: bool,
    backdrop: bool,
    platform: bool,
) -> Result<(String, String)> {
    // Only the shared snapshot and revision exports are declared in Session.h.
    let shared =
        |name: &str| name.starts_with("exact_snapshot_") || name.starts_with("exact_revision_");
    for implementation in [
        include_str!("../../../src/snapshot.rs"),
        include_str!("../../../src/revision.rs"),
        include_str!("../../../src/observation.rs"),
    ] {
        for line in implementation.lines() {
            if let Some(declaration) = line.strip_prefix("pub unsafe extern \"C\" fn ") {
                let name = declaration.split('(').next().unwrap();
                if !shared(name) {
                    continue;
                }
                // `host_hooks` adds the optional choice declarations.
                let count = [source, selection::CHOICE_HEADER]
                    .iter()
                    .map(|header| header.matches(&format!("{name}(")).count())
                    .sum::<usize>();
                reject_if!(count != 1 =>
                    "image export {name} has {count} declarations; restore exactly one in Session.h or CHOICE_HEADER");
            }
        }
    }
    let (mut header, mut swift) = (String::new(), String::new());
    // The flat admission block in Session.h also guards the callback types.
    let mut omit = false;
    for line in source.lines() {
        match line {
            "#ifdef SCENE_ADMISSION" => omit = !admission,
            "#endif" => omit = false,
            _ => {}
        }
        if omit || !line.ends_with(';') {
            continue;
        }
        let Some(start) = line.find("exact_") else {
            continue;
        };
        let end = line[start..]
            .find('(')
            .ok_or("C image export has no parameters; restore its declaration")?
            + start;
        let name = &line[start..end];
        if !shared(name) {
            continue;
        }
        reject_if!(source.matches(&format!("{name}(")).count() != 1 =>
            "image export {name} must have one declaration; restore Session.h");
        if !platform && name.ends_with("_platform_paint") {
            continue;
        }
        if !backdrop && name == "exact_snapshot_backdrop_colour" {
            continue;
        }
        if !shared_labels && name == "exact_snapshot_visit_shared_labels" {
            continue;
        }
        if !modal_panels
            && matches!(
                name,
                "exact_snapshot_set_modal_panel"
                    | "exact_snapshot_modal_dialog"
                    | "exact_snapshot_dialog_can_open"
            )
        {
            continue;
        }
        let image = name.replacen("exact_", "exact_images_", 1);
        let declaration = line.replace(name, &image);
        header += &if name.ends_with("_header") {
            declaration.replace(&format!("*{image}"), &format!("* _Nonnull {image}"))
        } else {
            declaration
        };
        header.push('\n');
        if name.starts_with("exact_snapshot_visit_") {
            // Swift infers a closure for an untyped alias, but visitors cross back into C.
            header += &format!("typedef __typeof__(&{image}) {name}_fn;\n");
            swift += &format!("let {name}: {name}_fn = {image}\n");
        } else {
            swift += &format!("let {name} = {image}\n");
        }
    }
    Ok((header, swift))
}

/// Whether app.json names assets, or widgets and Live Activities that can draw them.
pub(super) fn declared(manifest: &contract::Manifest) -> bool {
    let declares = |key: &str| manifest.json[key].get(0).is_some();
    let own = &manifest.json["host"]["ios"]["assets"];
    let listed = manifest.json.get("assets").is_some() || own.is_array();
    listed || declares("widgets") || declares("live_activities")
}

pub(super) fn copy_assets(from: &Path, to: &Path) -> Result<()> {
    resident::copy_dir(from, to, false)
}

/// The table number depends on the other sparse rows in this archive.
pub fn emit_image_fade(companion: bool, header: &mut String, swift: &mut String) {
    let prefix = if companion { "exact_images" } else { "exact" };
    *header += &format!(
        "typedef struct {{ uint32_t node; float fade; uint32_t offset, count; }} ExactImageStandIn;\n\
         const ExactImageStandIn *{prefix}_revision_image_stand_ins(const void *, size_t *);\n\
         const uint8_t *{prefix}_snapshot_image_stand_in(const void *, uint32_t, float *, size_t *);\n"
    );
    *swift += &format!(
        r#"
func withImageArrivals(_ nodes: [UInt32], _ revision: Revision) -> [UInt32] {{
  var count = 0
  let rows = {prefix}_revision_image_stand_ins(revision.raw, &count)
  if count == 0 {{ return nodes }}
  return nodes + UnsafeBufferPointer(start: rows, count: count).lazy.map(\.node)
}}

func imageStandIn(_ scene: Snapshot, _ id: UInt32) -> (String, Float) {{
  var fade: Float = 0
  let name = stringBytes {{ {prefix}_snapshot_image_stand_in(scene.raw, id, &fade, $0) }}
  return (name, fade)
}}

@MainActor func prepareImageArrival(_ view: SceneImageView, _ scene: Snapshot, _ id: UInt32, _ source: String, _ kind: UInt32) {{
  let (name, fade) = imageStandIn(scene, id)
  view.prepareArrival(source, kind, name, fade)
}}
"#
    );
    *swift += include_str!("../../../image-pipeline/ImageArrival.swift");
}

#[cfg(test)]
#[path = "images_tests.rs"]
mod tests;
