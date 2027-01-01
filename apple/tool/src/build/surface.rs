//! The Swift side of the canvases that an app's own Rust type draws (LLP 1009).
use super::core_archive::artifacts;
use super::*;
pub use exact_surface_build::{canvas_refusals, has_drawer, hears_surfaces};
use exact_surface_build::{cargo, engine_of, path_dependency};
pub(super) use exact_surface_build::{
    crate_name, dependency, drawer, engine, package, package_name, patches, refresh_lock,
    shader_file, Rows, APP_LOCK,
};
use exact_surface_build::{Calls, Target};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::process::{Command, Stdio};

use exact_surface_build::shader::{shader_canvases, Shaders};

pub fn has_shader(plan: &exact_plan::Plan) -> bool {
    shader_canvases(plan).next().is_some()
}

/// A shader canvas supplies its own generated surface even without a manifest row.
pub fn draws_with_gpu(manifest: &contract::Manifest, plan: &exact_plan::Plan) -> bool {
    manifest.draws_in_rust() || has_shader(plan)
}

/// Check the same files and uniforms for both Apple products before selecting a link unit.
pub fn apple_shaders(
    plan: &exact_plan::Plan,
    app: &Path,
    standalone: bool,
) -> std::result::Result<Shaders, String> {
    for (name, node) in shader_canvases(plan) {
        if !standalone || contract::delivery_file(app).is_file() {
            return Err(format!("{name} needs a standalone Apple build without signed updates. Remove delivery.json or use a gradient."));
        }
        if exact_shader_build::read_from_two_places(plan, node.0 as usize, name) {
            return Err(format!("{name}: {}", exact_shader_build::ONE_PLACE));
        }
    }
    Shaders::read(plan, app, |_, _| Ok(()))
}

impl Given {
    pub fn omit_shader_sources(&self, bundle: &Path) -> std::result::Result<(), String> {
        self.shaders.omit_sources(bundle)
    }

    pub fn read_shaders(
        &mut self,
        plan: &exact_plan::Plan,
        app: &Path,
        standalone: bool,
    ) -> std::result::Result<(), String> {
        self.shaders = apple_shaders(plan, app, standalone)?;
        self.shaders.bind_clock(&mut self.calls);
        Ok(())
    }
}

mod linux;
mod web;
pub use linux::library as linux_library;
pub use web::{module as web_module, repairs, Module as WebModule};

/// A Swift function that tells an app's own surface from a game's, by its name.
pub fn drawn_selector(rows: &Rows) -> String {
    let drawn = rows.iter().filter(|(_, row)| drawer(row).is_some());
    let names: Vec<_> = drawn.map(|(name, _)| name).collect();
    if names.is_empty() {
        return String::new();
    }
    format!("func drawsSurface(_ name: String?) -> Bool {{ {names:?}.contains(name) }}\n")
}

/// What a plan passes to the surfaces: the arguments of each canvas, and the app's fonts.
#[derive(Default)]
pub struct Given {
    pub(super) capture: bool,
    pub(super) editor: bool,
    pub(super) shaders: Shaders,
    calls: Calls,
    /// Values of `exact_apple_world::surface::Face` in Rust.
    fonts: String,
}

pub fn given(plan: &exact_plan::Plan, map: &contract::SourceMap) -> Given {
    Given {
        calls: map.surface_calls(plan),
        editor: surface_editor(plan),
        shaders: Shaders::default(),
        capture: exact_core_plan::uses_canvas_capture(plan),
        fonts: fonts(plan),
    }
}

pub fn capture_folders(
    plan: &exact_plan::Plan,
    config: &serde_json::Value,
    rows: &Rows,
) -> std::result::Result<Option<Vec<String>>, String> {
    use exact_surface_build::capture::{check, Drawing};
    check(plan, config, Drawing::Surfaces(rows)).map_err(|why| why.message)
}

/// A surface takes text without a page key handler. A bound mode can change while mounted.
pub fn surface_editor(plan: &exact_plan::Plan) -> bool {
    use exact_schema::PropId::InputMode;
    plan.nodes.iter().any(|node| {
        node.surface.is_some()
            && crate::selection::has_prop(plan, &node, InputMode)
            && exact_core_plan::literal_text(plan, &node, InputMode)
                .is_none_or(|mode| mode.eq_ignore_ascii_case("text"))
    })
}

pub const EDITOR_HEADER: &str = include_str!("../../../world/include/exact_world_editor.h");

pub const CAPTURE_HEADER: &str = include_str!("../../../world/include/exact_world_capture.h");

/// Use the image loader's app roots and send capture events through each host's native input.
pub fn capture_links(folders: &[String], mac: bool) -> String {
    let paths: Vec<_> = folders.iter().map(|folder| folder.as_bytes()).collect();
    let (root, post) = if mac {
        (
            "(Bundle.main.bundleIdentifier ?? \"\", NSTemporaryDirectory())",
            r#"
    guard !retired, let session, let snapshot, let node = snapshot.node(id) else { return }
    let target = ExactSceneTarget(revision: snapshot.header.revision, node: id, generation: node.generation)
    _ = postAppNativeEvent(session, target, SceneNativeEvent.capture.rawValue, value, snapshot)
    take()"#,
        )
    } else {
        (
            "nil",
            r#"
    guard let target = snapshot?.nativeTarget(id) else { return }
    nativeInput(target, .capture, value: value)"#,
        )
    };
    format!(
        r#"
extension SessionView {{
  static let captureFiles = ExactAppFiles(home: NSHomeDirectory(), mac: {root})
  static let captureFolders: [[UInt8]] = {paths:?}
  func capturedCanvas(_ id: UInt32, _ value: String) {{{post}
  }}
}}
"#
    )
}

fn fonts(plan: &exact_plan::Plan) -> String {
    let mut out = String::new();
    for family in &plan.families {
        for face in family.faces.iter().map(|id| plan.face(id)) {
            let (family, source) = (plan.str(family.name), plan.str(face.source).trim());
            let (weights, italic) = ([face.weight, face.weight_max], face.italic);
            writeln!(out, "    exact_apple_world::surface::Face {{ family: {family:?}, source: {source:?}, weights: {weights:?}, italic: {italic} }},").unwrap();
        }
    }
    out
}

pub(super) fn header() -> &'static str {
    include_str!("../../../world/include/exact_world_surface.h")
}

/// A role, a token or any of its mode variants can supply the native name.
pub fn surface_platform(plan: &exact_plan::Plan, host: &str) -> bool {
    use exact_core_plan::{platform_name, surface_colour, surface_colours};
    plan.has_surface_colors()
        && plan
            .surfaces
            .iter()
            .flat_map(|s| s.args.iter())
            .filter_map(|arg| surface_colour(plan, arg))
            .flat_map(|text| surface_colours(plan, text))
            .any(|c| platform_name(&c.own.unwrap_or(c.value), host).is_some())
}

pub const MAC_SURFACE_TRAITS: &str = r#"
extension SurfaceView {
  override func viewDidMoveToWindow() {
    super.viewDidMoveToWindow()
    let center = NotificationCenter.default
    let change = NSColor.systemColorsDidChangeNotification
    center.removeObserver(self, name: change, object: nil)
    if window != nil {
      center.addObserver(self, selector: #selector(surfaceColoursChanged(_:)), name: change, object: nil)
    }
  }

  override func viewDidChangeEffectiveAppearance() {
    super.viewDidChangeEffectiveAppearance()
    surfaceColoursChanged(nil)
  }

  @objc private func surfaceColoursChanged(_ note: Notification?) {
    // A scheme command can follow the last scene of a turn. Read after the scope walk.
    DispatchQueue.main.async { [weak self] in self?.turned() }
  }
}
"#;

pub(super) const TRAITS: &str = r#"
extension SurfaceView {
  override func tintColorDidChange() {
    super.tintColorDidChange()
    DispatchQueue.main.async { [weak self] in self?.turned() }
  }

  override func traitCollectionDidChange(_ previous: UITraitCollection?) {
    super.traitCollectionDidChange(previous)
    guard traitCollection.hasDifferentColorAppearance(comparedTo: previous) else { return }
    // UIKit can finish applying an inherited scheme after the session's turn.
    DispatchQueue.main.async { [weak self] in self?.turned() }
  }
}
"#;

/// The callback reads the view synchronously while the session binds its arguments.
pub fn surface_args_header(prefix: &str) -> String {
    format!("const uint8_t *{prefix}surface_args(void *, uint32_t, uint32_t, size_t *, uint32_t *, void *, uint64_t (*)(void *, uint32_t, const uint8_t *, size_t));\n")
}

/// Members of `SessionView` that `SurfaceView.swift` needs. `ready` says when the session takes
/// an event, and `post` sends one.
pub fn swift_hooks(
    base: &str,
    shaders: bool,
    events: bool,
    colours: (bool, bool),
    scopes: bool,
    ready: &str,
    post: &str,
) -> String {
    let palette = surface_palette(base == "MacWorldView", colours, scopes);
    let picture = if shaders {
        format!(
            "static let shaderPrefix = {:?}\n{}",
            exact_shader_build::SHADER,
            include_str!("../../../surface/swift/Shader.swift")
        )
    } else {
        r#"struct ShaderPicture {
    var scale: CGFloat { 1 }
    static func matches(_: String) -> Bool { false }
    func lifecycle() {}
    func bind(_: SurfaceView, _: UnsafePointer<UInt8>, _: Int) {}
    func failed(_: SurfaceView, _: String) {}
  }"#
        .to_owned()
    };
    let post = if events {
        format!("\n    let kind: SceneNativeEvent = failed ? .imageerror : .message{post}")
    } else {
        String::new()
    };
    format!(
        "  typealias SurfaceBase = {base}
  {picture}
  {palette}
  var takesSurfaceEvents: Bool {{ {ready} }}
  func postSurfaceEvent(_ id: UInt32, _ value: String, failed: Bool = false) {{{post}}}
"
    )
}

/// The file in the world table's crate that lists the app's fonts.
pub(super) const FONTS: &str = "surface-fonts.rs";

fn bake_target(target: &str) -> Result<Target> {
    Ok(match target {
        web::TARGET => Target::Web,
        "macos" => Target::Metal("MacOs"),
        "ios" => Target::Metal("Ios"),
        "ios-sim" => Target::Metal("IosSimulator"),
        "tvos" => Target::Metal("Tvos"),
        "tvos-sim" => Target::Metal("TvosSimulator"),
        _ => return Err(format!("unsupported surface shader target {target:?}").into()),
    })
}

/// Bakes the surfaces of the world table in `crate_dir`, which also includes the app's fonts.
/// `target` is the name that a world's `bake_shaders` takes.
pub(super) fn bake(
    root: &Path,
    (rows, given): (&Rows, &Given),
    dirs: &BTreeMap<String, PathBuf>,
    lock: Option<&Path>,
    target: &str,
    crate_dir: &Path,
) -> Result<Vec<Vec<u8>>> {
    let target = bake_target(target)?;
    if has_drawer(rows) && !matches!(target, Target::Web) {
        let fonts = format!("&[\n{}]\n", given.fonts);
        fs::write(crate_dir.join(FONTS), fonts)?;
    }
    Ok(exact_surface_build::bake(
        root,
        (rows, &given.calls),
        dirs,
        lock,
        target,
        (crate_dir, &crate_dir.join("bake-target")),
    )?)
}

/// The file of `package` that ends in `extension`, where Cargo's messages say it wrote it.
fn built(messages: &[u8], package: &str, extension: &str) -> Option<PathBuf> {
    let messages = String::from_utf8_lossy(messages);
    artifacts(&messages, &package.replace('-', "_"))
        .filter_map(|row| {
            let mut files = row["filenames"]
                .as_array()?
                .iter()
                .filter_map(|f| f.as_str());
            files.find(|f| f.ends_with(extension)).map(PathBuf::from)
        })
        .last()
}

/// The files that Cargo's record of a build lists, where a space in a name has a backslash.
fn sources(record: &str) -> impl Iterator<Item = PathBuf> + '_ {
    let files = record.split_once(": ").map_or("", |(_, files)| files);
    let files = files.trim_end().replace("\\ ", "\0");
    let files: Vec<_> = files.split(' ').map(|f| f.replace('\0', " ")).collect();
    files
        .into_iter()
        .filter(|f| !f.is_empty())
        .map(PathBuf::from)
}

fn surface_palette(mac: bool, (enabled, platform): (bool, bool), scopes: bool) -> String {
    let signature =
        "func surfaceColour(_ view: SurfaceView, _ node: UInt32, _ role: UInt32, _ bytes: UnsafePointer<UInt8>? = nil, _ count: Int = 0) -> UInt64";
    if !enabled {
        return format!("{signature} {{ .max }}");
    }
    let scope = if scopes {
        r#"// A surface can bind before its ancestors have installed their appearance.
    var scheme: Bool?
    var accent: ExactSceneColourScope?
    var current: UInt32? = node
    while let id = current, let snapshot {
      if let row: ExactSceneColourScope = snapshot.row(id, .colourscope) {
        if scheme == nil, row.scheme & 3 != 0 {
          scheme = row.scheme & 3 == SceneScopeScheme.dark.rawValue
        }
        if accent == nil, row.accent != SceneScopeAccent.inherit.rawValue { accent = row }
        if scheme != nil && (role == 0 || accent != nil) { break }
      }
      current = UInt32(exactly: snapshot.parent(id))
    }"#
    } else {
        "let scheme: Bool? = nil"
    };
    let local = if scopes {
        r#"let rgba = accent.flatMap { row -> UInt64? in
      guard row.accent == SceneScopeAccent.rgba.rawValue else { return nil }
      return UInt64(dark ? row.dark : row.light)
    }"#
    } else {
        "let rgba: UInt64? = nil"
    };
    let (appearance, native, tint, resolve) = if mac {
        (
            r#"var drawing = macViewAppearance(view)
    if let scheme, macAppearanceIsDark(drawing) != scheme {
      // AppKit applies Increase Contrast to the base appearance of each family.
      let family = drawing.bestMatch(from: [.aqua, .darkAqua, .vibrantLight, .vibrantDark])
      if family == .vibrantLight || family == .vibrantDark {
        drawing = NSAppearance(named: scheme ? .vibrantDark : .vibrantLight)!
      } else {
        drawing = NSAppearance(named: scheme ? .darkAqua : .aqua)!
      }
    }
    let dark = macAppearanceIsDark(drawing)"#,
            "NSColor",
            ".controlAccentColor",
            r#"var resolved: NSColor?
    drawing.performAsCurrentDrawingAppearance {
      resolved = colour.usingColorSpace(.sRGB)
    }
    guard let rgb = resolved else { return .max }
    let channels = [rgb.redComponent, rgb.greenComponent, rgb.blueComponent, rgb.alphaComponent]"#,
        )
    } else {
        (
            r#"var traits = view.traitCollection
    if let scheme {
      let style: UIUserInterfaceStyle = scheme ? .dark : .light
      if traits.userInterfaceStyle != style {
        traits = UITraitCollection(traitsFrom: [traits, UITraitCollection(userInterfaceStyle: style)])
      }
    }
    let dark = traits.userInterfaceStyle == .dark"#,
            "UIColor",
            "view.window?.tintColor ?? .systemBlue",
            r#"let resolved = colour.resolvedColor(with: traits)
    guard let space = CGColorSpace(name: CGColorSpace.sRGB),
      let channels = resolved.cgColor.converted(to: space, intent: .defaultIntent, options: nil)?.components,
      channels.count == 4 else { return .max }"#,
        )
    };
    let mut out = String::new();
    if platform {
        let classes = exact_forma::apple_class_colours(mac).collect::<Vec<_>>();
        writeln!(out, "private static let surfaceClassColours = {classes:?}").unwrap();
    }
    out += &format!(
        r#"{signature} {{
    {scope}
    {appearance}
    if role == 0 {{ return dark ? 1 : 0 }}
    {local}
    let colour: {native}
    switch role {{
    case .max: return rgba ?? .max
"#
    );
    if platform {
        let asset = if mac {
            "NSColor(named: NSColor.Name(asset))"
        } else {
            "UIColor(named: asset, in: nil, compatibleWith: traits)"
        };
        let named_tint = if mac {
            String::new()
        } else {
            let source = if scopes {
                format!("accent == nil ? view.tintColor : ({tint})")
            } else {
                "view.tintColor".to_owned()
            };
            format!(
                r#"}} else if name == "tintColor" {{
        if let rgba {{ return rgba }}
        colour = {source}
      "#
            )
        };
        write!(
            out,
            r#"    case .max - 1:
      guard let bytes else {{ return .max }}
      let name = String(decoding: UnsafeBufferPointer(start: bytes, count: count), as: UTF8.self)
      if name.hasPrefix("named:") {{
        let asset = String(name.dropFirst(6))
        guard let found = {asset} else {{ return .max }}
        colour = found
      {named_tint}}} else {{
        guard Self.surfaceClassColours.contains(name) else {{ return .max }}
        let selector = NSSelectorFromString(name)
        guard {native}.responds(to: selector),
          let found = {native}.perform(selector)?.takeUnretainedValue() as? {native}
        else {{ return .max }}
        colour = found
      }}
"#
        )
        .unwrap();
    }
    let mut tinted = Vec::new();
    for (index, role) in exact_schema::COLOR_ROLES.iter().enumerate() {
        let property = if mac { role.macos } else { role.ios };
        let value = match property {
            "@fallback" => continue,
            "@tint" => {
                tinted.push((index + 1).to_string());
                continue;
            }
            "@tint/0.2" => {
                writeln!(out, "    case {}:", index + 1).unwrap();
                out += "      if let rgba { return (rgba & 0xffffff00) | 0x33 }\n";
                writeln!(out, "      colour = ({tint}).withAlphaComponent(0.2)").unwrap();
                continue;
            }
            name if !mac || name.starts_with("system") || name.ends_with("SystemFillColor") => {
                format!(".{}", name.strip_suffix("Color").unwrap())
            }
            name => format!(".{name}"),
        };
        writeln!(out, "    case {}: colour = {value}", index + 1).unwrap();
    }
    let tinted = tinted.join(", ");
    out + &format!(
        r#"    case {tinted}:
      if let rgba {{ return rgba }}
      colour = {tint}
    default: return .max
    }}
    {resolve}
    return channels.reduce(0) {{ ($0 << 8) | UInt64((min(1, max(0, $1)) * 255).rounded()) }}
  }}"#
    )
}

#[cfg(test)]
#[path = "surface_tests.rs"]
mod tests;
