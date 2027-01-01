use std::{fs, process::Command};

#[test]
fn seeded_widget_failures_keep_input_out_of_diagnostics() {
    check_widget_failures(false);
}

#[test]
fn seeded_widget_failures_keep_input_out_of_uikit_logs() {
    check_widget_failures(true);
}

#[test]
fn a_prop_with_a_default_always_has_a_value_in_swift() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("modules/editor");
    fs::create_dir_all(&dir).unwrap();
    let packages = r#"{"packages":["local/editor"]}"#;
    fs::write(temp.path().join("app.json"), packages).unwrap();
    fs::write(
        dir.join("module.contract"),
        "module:\n  view text-editor:\n    prop paused: boolean = false\n    prop note: option<string> = null\n",
    )
    .unwrap();
    let schema = exact_module_schema::local::interface(temp.path(), "local/editor").unwrap();
    let mut source = String::new();
    super::emit(&schema, "LocalEditor", "EditorModule", false, &mut source);
    let props = "    let paused: Bool\n    let note: String?\n";
    assert!(source.contains(props), "{source}");
}

fn details_after<'a>(output: &'a str, prefix: &str) -> Vec<&'a str> {
    output
        .lines()
        .filter_map(|line| line.split_once(prefix).map(|(_, detail)| detail))
        .collect()
}

fn check_widget_failures(uikit: bool) {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path();
    let dir = app.join("modules/editor");
    fs::create_dir_all(&dir).unwrap();
    fs::write(app.join("app.json"), r#"{"packages":["local/editor"]}"#).unwrap();
    fs::write(
        dir.join("module.contract"),
        "module:\n  view text-editor:\n    prop lines: string[]\n    prop card: option<Id<Card>>\n",
    )
    .unwrap();
    let schema = exact_module_schema::local::interface(app, "local/editor").unwrap();
    let framework = if uikit { "UIKit" } else { "AppKit" };
    let mut source = format!("import {framework}\n");
    let bindings =
        exact_module_schema::codegen::generate_swift6_package(&schema, &["core"], "Foundation")
            .unwrap();
    source.push_str(&bindings[0].content);
    super::emit(&schema, "LocalEditor", "EditorModule", false, &mut source);
    source.push_str(
        r##"
typealias SceneNativeEvent = ExactNativeAction
@MainActor func exactAppModule(_ tag: String) -> (ExactModule.Type, String)? {
  (EditorModule.self, Editor.tag)
}
final class EditorModule: ExactModule {
  override class var views: [String: ExactNativeFactory] {
    [Editor.tag: Editor.factory(measureAtWidth: { width, props, context in
      #if os(macOS)
        precondition(context === NSAppearance.currentDrawing())
      #else
        precondition(context == UITraitCollection.current)
      #endif
      precondition(props.lines.isEmpty && props.card == ExactId_Card(rawValue: "01"))
      switch width {
      case 1: return (.nan, nil)
      case 2: return (10, 11)
      case 3: return nil
      case 4: return (CGFloat(Float.greatestFiniteMagnitude), nil)
      case 5: return (33_554_432, nil)
      case 6: return (33_554_430, 33_554_430)
      case 7: return (10, -0.0)
      case 8: return (10, CGFloat(10).nextUp)
      case 9: return (CGFloat(10).nextUp, CGFloat(10).nextUp)
      case 10: return (0.001, nil)
      default: return (width / 2, 8)
      }
    }) { _, events in Editor(events: events) }]
  }
}
struct EditorError: Error, CustomStringConvertible { let description: String }
enum Style: String, Decodable { case plain }
struct Line: Decodable {
  let count: Int
  let style: Style?
}
struct Accounts: Decodable {
  enum AccountID: CodingKey {
    case account(Int)
    init?(intValue: Int) { self = .account(intValue) }
    init?(stringValue: String) {
      guard let id = Int(stringValue) else { return nil }
      self = .account(id)
    }
    var intValue: Int? { switch self { case .account(let id): return id } }
    var stringValue: String { String(intValue!) }
  }
  init(from decoder: Decoder) throws {
    let values = try decoder.container(keyedBy: AccountID.self)
    for key in values.allKeys { _ = try values.decode(Line.self, forKey: key) }
  }
}
struct Document: Decodable {
  let byID: Accounts?
  let byName: [String: Line]?
}
final class Editor: LocalEditor_TextEditor {
  let field = ExactNativeView(frame: .zero)
  var parkOnDestroy: ExactNativeView?
  private(set) var viewReads = 0
  override var view: ExactNativeView {
    viewReads += 1
    return field
  }
  override func update(_ props: Props) throws {
    guard let text = props.lines.first else {
      precondition(props.card == ExactId_Card(rawValue: "01"))
      return
    }
    if text.hasPrefix("{") {
      _ = try JSONDecoder().decode(Document.self, from: Data(text.utf8))
    }
    throw EditorError(description: text)
  }
  override func destroy() {
    if let parkOnDestroy {
      precondition(field.superview == nil, "destroy received an attached view")
      parkOnDestroy.addSubview(field)
    }
    print("destroy")
  }
}
@main struct Exercise {
  @MainActor static func main() throws {
    let host = ExactNativeView(frame: .zero)
    let mount = NativeMount()
    func show(_ json: String) throws {
      try mount.configure(owner: host, parent: host, node: 1, generation: 1,
        payload: "local-s6-editor-text-editor\0" + json) { _, _ in }
      AppModuleHost.owned(by: host).applied(true)
    }
    func checkPlaceholder() {
      precondition(mount.instance == nil && host.subviews.count == 1)
      #if os(macOS)
        let text = (host.subviews[0] as? NSTextField)?.stringValue
      #else
        let text = (host.subviews[0] as? UILabel)?.text
      #endif
      precondition(text == "Native view unavailable")
    }
    let good = #"{"lines":[],"card":"01"}"#
    func measure(_ width: Float, _ json: String) -> [Float] {
      let tag = Array("probe".utf8)
      let props = Array(json.utf8)
      var baseline: Float = -1
      let height = exactMeasureNative(tag, tag.count, props, props.count, width, &baseline)
      return [height, baseline]
    }
    precondition(measure(100, good) == [50, 8])
    precondition(measure(6, good) == [33_554_430, 33_554_430])
    precondition(measure(7, good) == [10, 0])
    precondition(measure(9, good) == [10, 10])
    for width: Float in [1, 2, 3, 4, 5, 8, 10] {
      precondition(measure(width, good) == [0, -1])
    }
    precondition(measure(100, #"{"lines":[123456789]}"#) == [0, -1])
    for parkEarly in [false, true] {
      try show(good)
      let editor = mount.instance as! Editor
      let parking = ExactNativeView(frame: .zero)
      precondition(editor.field.superview === host)
      if parkEarly {
        parking.addSubview(editor.field)
      } else {
        editor.parkOnDestroy = parking
      }
      mount.teardown()
      precondition(editor.field.superview === parking, "teardown removed a parked view")
      precondition(editor.viewReads == 1, "teardown read the widget's view again")
    }
    let bad = #"{"lines":["PRIVATE_INPUT"]}"#
    let accounts = #"{"lines":["{\"byID\":{\"834917259\":{\"count\":false}}}"]}"#
    let numbers = #"{"lines":["{\"byName\":{\"834917259\":{\"count\":false}}}"]}"#
    let names = #"{"lines":["{\"byName\":{\"PRIVATE_KEY\":{\"count\":false}}}"]}"#
    for props in [bad, accounts, numbers, names, #"{"lines":[123456789]}"#, "{}"] {
      mount.teardown()
      for _ in 0..<2 {
        try show(props)
        checkPlaceholder()
      }
      try show(good)
      precondition(host.subviews.count == 1 && host.subviews.first === mount.instance?.view)
    }
    mount.teardown()
    let corrupt = #"{"lines":["{\"byName\":{\"PRIVATE_KEY\":{\"count\":1,\"style\":\"PRIVATE_VALUE\"}}}"]}"#
    for props in [bad, corrupt] {
      try show(good)
      precondition(mount.instance != nil)
      #if os(macOS)
        do {
          try show(props)
          fatalError("AppKit accepted a failed update")
        } catch let refusal as NativeViewRefusal {
          print(refusal)
          AppModuleHost.owned(by: host).applied(false)
        }
        precondition(mount.instance == nil && host.subviews.isEmpty)
      #else
        try show(props)
        checkPlaceholder()
      #endif
    }
  }
}
"##,
    );
    let probe = app.join("Editor.swift");
    fs::write(&probe, source).unwrap();
    let bin = app.join("editor");
    let mut build = crate::strings(&[
        "swiftc",
        "-parse-as-library",
        "modules/apple-runtime/ExactAppModules.swift",
        "apple/native-views/NativeProviders.swift",
        "apple/native-views/NativeMount.swift",
        probe.to_str().unwrap(),
        "-o",
        bin.to_str().unwrap(),
    ]);
    if uikit {
        let sdk = crate::run(
            "xcrun",
            &crate::strings(&["--sdk", "macosx", "--show-sdk-path"]),
        )
        .unwrap();
        let ios = format!("{sdk}/System/iOSSupport");
        let arch = if cfg!(target_arch = "aarch64") {
            "arm64"
        } else {
            "x86_64"
        };
        build.extend(crate::strings(&[
            "-target",
            &format!("{arch}-apple-ios17.0-macabi"),
            "-Fsystem",
            &format!("{ios}/System/Library/Frameworks"),
            "-L",
            &format!("{ios}/usr/lib"),
        ]));
    }
    for development in [true, false] {
        let mut build = build.clone();
        if development {
            build.extend(crate::strings(&["-D", "DEVELOPMENT"]));
        } else {
            build.push("-Osize".into());
        }
        crate::run("xcrun", &build).unwrap();
        let run = Command::new(&bin).output().unwrap();
        let log = String::from_utf8_lossy(&run.stderr);
        let out = String::from_utf8_lossy(&run.stdout);
        assert!(run.status.success(), "{out}\n{log}");
        assert_eq!(
            log.matches("Exact ignored a measurement for probe").count(),
            6
        );
        for value in [
            "PRIVATE_INPUT",
            "PRIVATE_KEY",
            "PRIVATE_VALUE",
            "123456789",
            "834917259",
        ] {
            assert!(!log.contains(value) && !out.contains(value), "{out}\n{log}");
        }
        // Each failed update destroys the mounted view. UIKit also retries the factory.
        let updates = if uikit { 4 } else { 2 };
        assert_eq!(
            out.lines().filter(|s| *s == "destroy").count(),
            2 + 6 * 3 + updates
        );
        let later = if uikit {
            details_after(
                &log,
                "Exact is recreating local-s6-editor-text-editor after setProps failed",
            )
        } else {
            details_after(&out, "Cannot update local-s6-editor-text-editor")
        };
        if development {
            assert_eq!(
                later,
                [
                    ": EditorError",
                    ": DecodingError.dataCorrupted at byName[].style"
                ]
            );
            assert_eq!(
                details_after(&log, "Exact local-s6-editor-text-editor "),
                [
                    "initial update failed with EditorError",
                    "initial update failed with DecodingError.typeMismatch at byID[].count",
                    "initial update failed with DecodingError.typeMismatch at byName[].count",
                    "initial update failed with DecodingError.typeMismatch at byName[].count",
                    "initial update failed with DecodingError.typeMismatch at lines[]",
                    "initial update failed with DecodingError.keyNotFound at lines",
                ]
            );
        } else {
            assert_eq!(later, ["", ""]);
            assert_eq!(
                log.matches("text-editor").count(),
                if uikit { 2 } else { 0 },
                "{log}"
            );
        }
    }
}

#[test]
fn answer_field_follows_appkit_geometry() -> crate::Result<()> {
    let app = crate::root().join("apple/tool/tests/native_views");
    let fixture = app.join("widgets");
    let schema = exact_module_schema::local::interface(&fixture, "local/answer-field").unwrap();
    let mut source =
        exact_module_schema::codegen::generate_swift6_package(&schema, &["core"], "Foundation")
            .unwrap()[0]
            .content
            .clone();
    let module = "LocalAnswerField";
    super::super::calls::adapter(&schema, module, "AnswerFieldModule", &mut source);
    super::emit(&schema, module, "AnswerFieldModule", false, &mut source);
    let provider = fixture.join("modules/answer-field");
    for file in ["apple/Edits.swift", "macos/AnswerField.swift"] {
        source.push_str(
            &fs::read_to_string(provider.join(file))?.replace("import ExactAppModules", ""),
        );
    }
    source.push_str(&fs::read_to_string(app.join("MacAnswer.swift"))?);
    let temp = tempfile::tempdir()?;
    let file = temp.path().join("Answer.swift");
    let bin = temp.path().join("check");
    fs::write(&file, source)?;
    crate::run(
        "xcrun",
        &crate::strings(&[
            "swiftc",
            "-parse-as-library",
            "modules/apple-runtime/ExactAppModules.swift",
            file.to_str().unwrap(),
            "-o",
            bin.to_str().unwrap(),
        ]),
    )?;
    crate::run(bin.to_str().unwrap(), &[])?;
    Ok(())
}
