//! `uniformLook` returns the last look while the traits and the colours behind the view stay the
//! same, and works it out again when one of them changes. A macOS `swiftc` runs the UIKit helpers
//! of `apple/uniform/` against stand-ins for UIKit's types.
#![cfg(target_os = "macos")]

use crate::screen::compile_and_run;

const PAGES: &str = include_str!("../uniform/Pages.swift");
const UIKIT_PAGES: &str = include_str!("../uniform/UIKitPages.swift");

fn extract(source: &str, from: &str, to: &str) -> String {
    let start = source
        .find(from)
        .unwrap_or_else(|| panic!("missing {from}"));
    let tail = &source[start..];
    let end = tail.find(to).unwrap_or_else(|| panic!("missing {to}"));
    tail[..end].to_owned()
}

const HARNESS: &str = r#"
import Foundation
import CoreGraphics
import QuartzCore

enum UIUserInterfaceStyle: Int { case light = 1, dark = 2 }

final class UITraitCollection: NSObject {
  let displayScale: CGFloat
  let userInterfaceStyle: UIUserInterfaceStyle
  init(scale: CGFloat = 2, style: UIUserInterfaceStyle = .light) {
    self.displayScale = scale
    self.userInterfaceStyle = style
  }
}

/// How often a colour was resolved.
final class Calls {
  var resolves = 0
}
let calls = Calls()
typealias PlatformColour = UIColor

final class UIColor: NSObject {
  static let clear = UIColor(0, 0, 0, 0)
  let resolver: (UITraitCollection) -> (CGFloat, CGFloat, CGFloat, CGFloat)
  let rgba: (CGFloat, CGFloat, CGFloat, CGFloat)?
  init(_ r: CGFloat, _ g: CGFloat, _ b: CGFloat, _ a: CGFloat) {
    self.rgba = (r, g, b, a)
    self.resolver = { _ in (r, g, b, a) }
  }
  init(dynamic: @escaping (UITraitCollection) -> (CGFloat, CGFloat, CGFloat, CGFloat)) {
    self.rgba = nil
    self.resolver = dynamic
  }
  func resolvedColor(with traits: UITraitCollection) -> UIColor {
    calls.resolves += 1
    let c = resolver(traits)
    return UIColor(c.0, c.1, c.2, c.3)
  }
  func getRed(_ r: UnsafeMutablePointer<CGFloat>, green g: UnsafeMutablePointer<CGFloat>,
              blue b: UnsafeMutablePointer<CGFloat>, alpha a: UnsafeMutablePointer<CGFloat>) -> Bool {
    guard let c = rgba else { return false }
    r.pointee = c.0; g.pointee = c.1; b.pointee = c.2; a.pointee = c.3
    return true
  }
}

@MainActor class UIView: NSObject {
  private(set) weak var superview: UIView?
  var traitCollection = UITraitCollection()
  let layer = CALayer()
  let frame = CGRect(x: 0, y: 0, width: 100, height: 100)
  var bounds: CGRect { frame }
  var backgroundColor: UIColor?
  func addSubview(_ child: UIView) {
    child.superview = self
  }
}

@MainActor final class SessionView: UIView {}

@main struct Check {
  @MainActor static func main() {
    func check<T: Equatable>(_ got: T, _ wanted: T, line: UInt = #line) {
      guard got != wanted else { return }
      print("line \(line): got \(got), wanted \(wanted)")
      exit(1)
    }

    let host = SessionView()
    host.backgroundColor = UIColor { $0.userInterfaceStyle == .dark ? (0, 0, 0, 1) : (1, 1, 1, 1) }
    let mid = UIView()
    let leaf = UIView()
    host.addSubview(mid)
    mid.addSubview(leaf)

    let light = UITraitCollection(scale: 2, style: .light)
    let dark = UITraitCollection(scale: 2, style: .dark)
    let scale3 = UITraitCollection(scale: 3, style: .light)
    host.traitCollection = light
    mid.traitCollection = light
    leaf.traitCollection = light

    // The first look resolves the colour behind the view.
    let first = uniformLook(host, leaf, nil)
    check(first.dark, false)
    check(first.scale, 2)
    check(first.ground, 0xffff_ffff)
    check(calls.resolves, 1)

    // A look with the same traits and colours resolves nothing.
    var last = first
    for _ in 0..<10 { last = uniformLook(host, leaf, last) }
    check(calls.resolves, 1)
    check(last.ground, 0xffff_ffff)

    // Dark appearance brings new traits.
    for view in [host, mid, leaf] { view.traitCollection = dark }
    let inDark = uniformLook(host, leaf, last)
    check(inDark.dark, true)
    check(inDark.ground, 0x0000_00ff)
    check(calls.resolves, 2)

    // So does another scale.
    for view in [host, mid, leaf] { view.traitCollection = scale3 }
    let larger = uniformLook(host, leaf, inDark)
    check(larger.scale, 3)
    check(larger.dark, false)
    check(larger.ground, 0xffff_ffff)

    // A new colour of a view behind, and a view that gets a colour, are seen with the same traits.
    host.backgroundColor = UIColor(0, 1, 0, 1)
    let green = uniformLook(host, leaf, larger)
    check(green.ground, 0x00ff_00ff)
    mid.backgroundColor = UIColor(0, 0, 1, 1)
    let blue = uniformLook(host, leaf, green)
    check(blue.ground, 0x0000_ffff)
    leaf.layer.cornerRadius = 4
    check(uniformLook(host, leaf, blue).ground, 0)
  }
}
"#;

fn run_probe(tag: &str, uikit_slice: &str) -> std::process::Output {
    let look_types = &PAGES[PAGES.find("struct UniformLook").unwrap()..];
    let source = format!("{HARNESS}\n{look_types}\n{uikit_slice}\n");
    compile_and_run(
        tag,
        &[("UniformLookCheck.swift", &source)],
        &["-parse-as-library"],
    )
}

#[test]
fn a_look_is_worked_out_again_when_the_traits_or_a_colour_behind_it_change() {
    let slice = extract(
        UIKIT_PAGES,
        "@MainActor func uniformLook(",
        "extension ExactScenePaint",
    );
    let output = run_probe("uniform-look", &slice);
    let log = String::from_utf8_lossy(&output.stdout);
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "stdout:\n{log}\nstderr:\n{err}");

    for (seed, check) in [
        ("traits", ", last.traits === traits"),
        ("colours", ", last.behind == behind"),
    ] {
        let stale = slice.replace(check, "");
        assert_ne!(stale, slice, "{seed}");
        let probe = run_probe(&format!("uniform-look-stale-{seed}"), &stale);
        assert!(!probe.status.success(), "stale {seed}");
    }
}

#[test]
fn preparation_waits_for_the_first_foreground_after_background_configuration() {
    let renderer = extract(
        UIKIT_PAGES,
        "@MainActor func prepareRenderer(",
        "extension UniformPages",
    );
    let source = format!("{renderer}\n{FOREGROUND}");
    let result = compile_and_run(
        "uniform-foreground",
        &[("Foreground.swift", &source)],
        &["-parse-as-library"],
    );
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

const FOREGROUND: &str = r#"
import Foundation

@MainActor final class UIApplication: NSObject {
  static let willEnterForegroundNotification = Notification.Name("foreground")
  enum State { case background, inactive }
  var applicationState = State.background
  func enter() {
    NotificationCenter.default.post(name: Self.willEnterForegroundNotification, object: self)
  }
}

let prepared = Notification.Name("prepared")

@MainActor func exact_uniform_prepare() {
  NotificationCenter.default.post(name: prepared, object: nil)
}

@MainActor final class Calls: NSObject {
  var count = 0
  @objc func record(_ notice: Notification) { count += 1 }
}

@main @MainActor struct Check {
  static func launch(_ configure: (UIApplication) -> Void) -> [Int] {
    let calls = Calls()
    let center = NotificationCenter.default
    center.addObserver(calls, selector: #selector(Calls.record), name: prepared, object: nil)
    defer { center.removeObserver(calls) }
    let app = UIApplication()
    configure(app)
    configure(app)
    UIApplication().enter()
    app.enter()
    var seen = [calls.count]
    app.applicationState = .inactive
    app.enter()
    seen.append(calls.count)
    app.enter()
    seen.append(calls.count)
    configure(app)
    seen.append(calls.count)
    return seen
  }

  static func main() {
    let expected = [0, 1, 1, 2]
    guard launch(prepareRenderer) == expected else { exit(1) }
    let missed = launch { app in
      if app.applicationState != .background { exact_uniform_prepare() }
    }
    guard missed != expected else { exit(2) }
  }
}
"#;
