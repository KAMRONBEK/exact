#![cfg(target_os = "macos")]
//! Compare the worker with fresh Core Text measurements across width changes.
//! Count misses at the Mac label hook and exercise the default worker when it declines.
//! Hold both Mac measurers and that default to one table of narrowest widths.
//! An app with inline atoms measures each as one item off the main thread too.

use std::{fs, path::PathBuf, process::Command};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf()
}

#[test]
fn worker_single_line_cache_matches_uncached_coretext_bit_for_bit() {
    let root = repo_root();
    let dir = std::env::temp_dir().join(format!(
        "exact-coretext-single-line-test-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");

    let ctm = fs::read_to_string(root.join("apple/worker/CoreTextMeasure.swift"))
        .expect("read CoreTextMeasure.swift");
    let cut1 = ctm
        .find("private final class WorkerHostAssocKey")
        .expect("WorkerHostAssocKey marker");
    let cut2 = ctm
        .find("func createWorkerCoreTextContext")
        .expect("createWorkerCoreTextContext marker");
    fs::write(
        dir.join("CoreTextMeasure.swift"),
        format!("{}\n{}", &ctm[..cut1], &ctm[cut2..]),
    )
    .expect("write CoreTextMeasure.swift");

    let txt =
        fs::read_to_string(root.join("host/macos/swift/Text.swift")).expect("read Text.swift");
    let cut3 = txt
        .find("struct MacLabelText")
        .expect("MacLabelText marker");
    fs::write(dir.join("TextMeasure.swift"), &txt[..cut3]).expect("write TextMeasure.swift");
    for file in [
        "swift/FittingWidth.swift",
        "tests/swift/NarrowestWidths.swift",
    ] {
        let source = root.join("apple").join(file);
        fs::copy(&source, dir.join(source.file_name().unwrap())).unwrap();
    }

    fs::write(dir.join("bridge.h"), exact_scene::TYPOGRAPHY_C_HEADER).unwrap();

    fs::write(dir.join("Scene.swift"), exact_scene::TYPOGRAPHY_SWIFT).unwrap();
    fs::copy(
        root.join("host/macos/swift/TextBox.swift"),
        dir.join("TextBox.swift"),
    )
    .unwrap();
    let harness = r#"import AppKit
import CoreText
import Foundation

final class SessionView: NSView {}
class MacTextBase: NSView {
  var bitmapHeight: CGFloat { bounds.height }
  func invalidateDisplay() {}
  func clearDisplay() {}
}
@inline(__always) func macWhitespaceIsPre(_ raw: UInt32) -> Bool {
  raw == SceneKernelWhiteSpace.pre.rawValue || raw == SceneKernelWhiteSpace.prewrap.rawValue
}
@inline(__always) func macWhitespaceIsPreLine(_ raw: UInt32) -> Bool {
  raw == SceneKernelWhiteSpace.preline.rawValue
}
@inline(__always) func macWhitespaceIsNowrap(_ raw: UInt32) -> Bool {
  raw == SceneKernelWhiteSpace.nowrap.rawValue
}
@inline(__always) func macWhitespaceWraps(_ raw: UInt32) -> Bool {
  !macWhitespaceIsNowrap(raw) && raw != SceneKernelWhiteSpace.pre.rawValue
}
@inline(__always) func resolveMacCustomFont(
  _: SessionView?, _: UInt32, _: CGFloat, _: UInt32, _: UInt32, _: UInt32
) -> NSFont? { nil }

let genericPreview = String(repeating: "a", count: 257)
let genericTitle = "日本語の見出し"
var macHooks = true
var macLabelCalls = 0
var normalized = 0
func workerTextAdvance(_: WorkerCoreTextMeasurer, _ width: CGFloat) -> CGFloat { width }
func workerLabelText(_: WorkerCoreTextMeasurer, _ text: String, _ whitespace: UInt32) -> String? {
  guard macHooks else { return nil }
  normalized += 1
  return text == genericPreview || text == genericTitle ? nil : normalizeMacWhitespace(text, whitespace: whitespace)
}
func workerSingleLabel(
  _: WorkerCoreTextMeasurer, _ text: String, _ label: CFAttributedString, _ font: CTFont,
  _ spacing: Float, _ width: CGFloat, _ clamp: Int, _ lineHeight: CGFloat?, _ alphabetic: Bool
) -> (metrics: ExactSceneMetrics, singleLineAdvance: CGFloat?)? {
  guard macHooks else { return nil }
  macLabelCalls += 1
  if text == genericPreview || text == genericTitle { return nil }
  return measureMacLabel(
    text, label as NSAttributedString, font: font, spacing: spacing, width: width, clamp: clamp,
    lineHeight: lineHeight, alphabetic: alphabetic)
}
func workerTextFrame(
  _: WorkerCoreTextMeasurer, _ text: CFAttributedString, _ width: CGFloat, _ clamp: Int
) -> CTFrame {
  macTextFrame(text as NSAttributedString, width: width, clamp: clamp).0
}

func bitsEq(_ a: ExactSceneMetrics, _ b: ExactSceneMetrics) -> Bool {
  a.width.bitPattern == b.width.bitPattern
    && a.height.bitPattern == b.height.bitPattern
    && a.baseline.bitPattern == b.baseline.bitPattern
}

let cached = WorkerCoreTextMeasurer()

// Stand-ins for an app's pills: a run that starts with an object replacement character is an
// item 40 points wide.
let pillText = "\u{FFFC}"
func holdsAtom(
  _ runs: UnsafeBufferPointer<ExactSceneMeasureRun>, _ bytes: UnsafeBufferPointer<UInt8>
) -> Bool {
  runs.count == 1 && bytes.dropFirst(Int(runs[0].text_offset)).starts(with: pillText.utf8)
}
func atomRun(_ run: NSAttributedString) -> NSAttributedString {
  guard run.string.hasPrefix(pillText) else { return run }
  return NSAttributedString(string: pillText, attributes: run.attributes(at: 0, effectiveRange: nil))
}
func atomAdvances(_ paragraph: NSAttributedString) -> NSAttributedString {
  let result = NSMutableAttributedString(attributedString: paragraph)
  var calls = CTRunDelegateCallbacks(
    version: kCTRunDelegateCurrentVersion, dealloc: { _ in }, getAscent: { _ in 10 },
    getDescent: { _ in 3 }, getWidth: { _ in 40 })
  for (at, unit) in paragraph.string.utf16.enumerated() where unit == 0xFFFC {
    result.addAttribute(
      NSAttributedString.Key(kCTRunDelegateAttributeName as String),
      value: CTRunDelegateCreate(&calls, nil)!, range: NSRange(location: at, length: 1))
  }
  return result
}
func pillFaults() -> [String] {
  let pill = pillText + "6 10 4 A label longer than its item"
  func width(_ texts: [String], _ offer: Float) -> Float {
    var bytes: [UInt8] = []
    let runs = texts.map { text in
      var run = ExactSceneMeasureRun()
      run.style.size = 14
      run.text_offset = UInt32(bytes.count)
      run.text_count = UInt32(text.utf8.count)
      bytes += Array(text.utf8)
      return run
    }
    return runs.withUnsafeBufferPointer { runs in
      bytes.withUnsafeBufferPointer {
        WorkerCoreTextMeasurer().measure(runs, ExactSceneMeasureParagraph(), $0, offer).width
      }
    }
  }
  let food = width(["Food ", "x"], .infinity) - width(["x"], .infinity)
  let cases: [(String, [String], Float, Float)] = [
    ("a pill", [pill], .infinity, 40), ("text and a pill", ["Food ", pill], .infinity, food + 40),
    ("the longest piece", ["a ", pill], -0.0, 40),
  ]
  return cases.compactMap { name, texts, offer, answer in
    let found = width(texts, offer)
    return abs(found - answer) <= 1 ? nil : "off-main: \(name) measured \(found), not \(answer)"
  }
}

func narrowestFaults() -> [String] {
  let main = narrowestWidthFaults("main thread") { runs, p, bytes, offer in
    var (p, out) = (p, ExactSceneMetrics())
    measureStyledTextMac(
      runs.baseAddress, runs.count, &p, bytes.baseAddress, bytes.count, offer, &out)
    return out
  }
  let mac = narrowestWidthFaults("off-main", WorkerCoreTextMeasurer().measure)
  macHooks = false
  defer { macHooks = true }
  return main + mac + narrowestWidthFaults("default worker", WorkerCoreTextMeasurer().measure)
}
let faults = narrowestFaults() + pillFaults()
if !faults.isEmpty {
  fputs(faults.joined(separator: "\n") + "\n", stderr)
  exit(1)
}

func runOne(
  _ measurer: WorkerCoreTextMeasurer, _ text: String, size: Float, weight: UInt32, family: UInt32,
  slant: UInt32, spacing: Float, lh: Float?, ws: UInt32, clamp: UInt32, offer: Float, trim: Bool = false
) -> ExactSceneMetrics {
  let utf8 = Array(text.utf8)
  var style = ExactSceneResolvedStyle()
  style.size = size
  style.weight = weight
  style.family = family
  style.slant = slant
  style.spacing = spacing
  if let lh {
    style.line_height = lh
    style.line_height_set = 1
  }
  var run = ExactSceneMeasureRun()
  run.style = style
  run.text_offset = 0
  run.text_count = UInt32(utf8.count)
  var para = ExactSceneMeasureParagraph()
  if trim {
    para.trim = SceneKernelTextBoxTrim.trimend.rawValue
    para.edge = SceneKernelTextBoxEdge.textalphabetic.rawValue
  }
  para.strut = style
  para.whitespace = ws
  para.clamp = clamp
  return utf8.withUnsafeBufferPointer { buf in
    withUnsafePointer(to: run) { rp in
      measurer.measure(UnsafeBufferPointer(start: rp, count: 1), para, buf, offer)
    }
  }
}

func caption(_ trim: Bool, _ text: String = "Daily goal") -> ExactSceneMetrics {
  runOne(cached, text, size: 40, weight: 400, family: 0, slant: 0, spacing: 0,
    lh: 56, ws: 0, clamp: 0, offer: 160, trim: trim)
}
precondition(caption(true, "").height == 0)
let plain = caption(false)
let trimmed = caption(true)
precondition(plain.height == 112 && bitsEq(plain, caption(false)))
precondition(abs(trimmed.height - trimmed.baseline - 56) < 0.01)

let texts = [
  "Short label",
  "Inspect the layout cache and measure the sidebar heading",
  "Trailing spaces   ",
  "Line one\nLine two",
  "🚀 Emoji prefix title",
  "ASCII prefix longer than sixty four bytes before adding an emoji 🚀 at the tail",
  "مرحبا بكم في اختبار قياس النص العربي mixed 123",
  "日本語のタイトル 12345",
  "Short paragraph that fits in one line at 1248px but wraps cleanly onto two lines when narrowed to 400px.",
]

var checked = 0
let styles: [(Float, UInt32, UInt32, UInt32, Float, Float?)] = [
  (13, 400, 0, 0, 0, nil),
  (15, 600, 5, 0, 0.4, 22),
  (14, 500, 0, 1, 0, nil),
]
for (ti, text) in texts.enumerated() {
  let (size, weight, family, slant, spacing, lh) = styles[ti % styles.count]
  for ws in [UInt32(0), 2, 4] {
    for clamp in [UInt32(0), 1, 2] {
      let uncachedMax = runOne(
        WorkerCoreTextMeasurer(), text, size: size, weight: weight, family: family, slant: slant,
        spacing: spacing, lh: lh, ws: ws, clamp: clamp, offer: 0)
      let intrinsic = uncachedMax.width
      for offer in [
        Float(1024), 1280, intrinsic + 1, intrinsic, max(1, intrinsic - 0.5),
        max(1, intrinsic * 0.5), 0,
      ] {
        let got = runOne(
          cached, text, size: size, weight: weight, family: family, slant: slant,
          spacing: spacing, lh: lh, ws: ws, clamp: clamp, offer: offer)
        let ref = runOne(
          WorkerCoreTextMeasurer(), text, size: size, weight: weight, family: family,
          slant: slant, spacing: spacing, lh: lh, ws: ws, clamp: clamp, offer: offer)
        if !bitsEq(got, ref) {
          fputs(
            "MISMATCH text=\(text.debugDescription) ws=\(ws) clamp=\(clamp) offer=\(offer) got=\(got) ref=\(ref)\n",
            stderr)
          exit(1)
        }
        checked += 1
      }
    }
  }
}
// Also cover pre-wrap (1) and pre-line (3) across multiline + wrapping inputs.
for text in ["Line one\nLine two", "Short paragraph that fits in one line at 1248px but wraps cleanly onto two lines when narrowed to 400px."] {
  for ws in [UInt32(1), 3] {
    for offer in [Float(0), 1280, 400, 1280] {
      let got = runOne(
        cached, text, size: 14, weight: 400, family: 0, slant: 0, spacing: 0, lh: nil, ws: ws,
        clamp: 0, offer: offer)
      let ref = runOne(
        WorkerCoreTextMeasurer(), text, size: 14, weight: 400, family: 0, slant: 0, spacing: 0,
        lh: nil, ws: ws, clamp: 0, offer: offer)
      if !bitsEq(got, ref) {
        fputs("MISMATCH ws=\(ws) offer=\(offer) got=\(got) ref=\(ref)\n", stderr)
        exit(1)
      }
      checked += 1
    }
  }
}

// Verify single-line width-invariant cache hits across distinct widths >= advance.
let hitMeasurer = WorkerCoreTextMeasurer()
macLabelCalls = 0
let m1 = runOne(
  hitMeasurer, "Sidebar pane heading", size: 14, weight: 500, family: 0, slant: 0, spacing: 0,
  lh: nil, ws: 0, clamp: 0, offer: 960)
assert(macLabelCalls == 1, "initial call must invoke measureMacLabel")
let m2 = runOne(
  hitMeasurer, "Sidebar pane heading", size: 14, weight: 500, family: 0, slant: 0, spacing: 0,
  lh: nil, ws: 0, clamp: 0, offer: 1216)
assert(macLabelCalls == 1, "wider offer must hit singleLine cache without re-invoking CoreText")
assert(bitsEq(m1, m2))
let m3 = runOne(
  hitMeasurer, "Sidebar pane heading", size: 14, weight: 500, family: 0, slant: 0, spacing: 0,
  lh: nil, ws: 0, clamp: 0, offer: m1.width)
assert(macLabelCalls == 1, "exact intrinsic width must hit singleLine cache")
assert(bitsEq(m1, m3))
let m4 = runOne(
  hitMeasurer, "Sidebar pane heading", size: 14, weight: 500, family: 0, slant: 0, spacing: 0,
  lh: nil, ws: 0, clamp: 0, offer: max(1, m1.width - 10))
assert(macLabelCalls == 2, "narrower offer below intrinsic advance must miss and re-wrap")
assert(m4.height > m1.height)

// A hit compares the normalized bytes before constructing another host string.
for label in ["A clean label longer than inline storage", String(repeating: " \t月\r\nB ", count: 96)] {
  for ws in UInt32(0)...4 {
    func read(_ text: String) -> ExactSceneMetrics {
      runOne(hitMeasurer, text, size: 14, weight: 400, family: 0, slant: 0, spacing: 0,
             lh: 18, ws: ws, clamp: 2, offer: 320)
    }
    let first = read(label)
    let before = normalized
    precondition(bitsEq(first, read(label)) && bitsEq(first, read(normalizeMacWhitespace(label, whitespace: ws))))
    precondition(before == normalized, "a cache hit rebuilt the host string")
  }
}

// A preview too long for the single-line cache still has a width-specific entry.
func measurePreview(_ offer: Float) -> ExactSceneMetrics {
  runOne(hitMeasurer, genericPreview, size: 14, weight: 400, family: 0, slant: 0, spacing: 0,
         lh: nil, ws: 0, clamp: 0, offer: offer)
}
macLabelCalls = 0
let preview = measurePreview(4096)
assert(preview.width < 4096)
assert(bitsEq(preview, measurePreview(4096)))
assert(macLabelCalls == 1, "identical preview offers must hit the generic cache")
assert(bitsEq(preview, measurePreview(4097)))
assert(macLabelCalls == 2, "long previews must stay out of the short-label cache")

// The default worker measures the whole line even for a non-ASCII title.
// When a narrow offer clips its advance it needs a width-specific entry.
func measureTitle(_ width: Float) -> ExactSceneMetrics {
  runOne(hitMeasurer, genericTitle, size: 14, weight: 400, family: 0, slant: 0, spacing: 0,
         lh: nil, ws: 0, clamp: 1, offer: width)
}
macLabelCalls = 0
let title = measureTitle(320)
assert(bitsEq(title, measureTitle(360)))
assert(macLabelCalls == 1, "a fitting title should reuse the default worker measurement")
assert(measureTitle(10).width == 10 && macLabelCalls == 2)
assert(bitsEq(title, measureTitle(320)) && macLabelCalls == 2)

let content = Array("One\nTwo\nThree".utf8)
var fixed = ExactSceneMeasureParagraph()
fixed.whitespace = SceneKernelWhiteSpace.prewrap.rawValue
fixed.strut.line_height_set = 1
fixed.strut.line_height = 22.75
fixed.strut.size = 13
var first = ExactSceneMeasureRun()
first.style = fixed.strut
first.text_count = 4
var rest = first
rest.text_offset = 4
rest.text_count = UInt32(content.count) - 4
rest.style.weight = 700
for clamp: UInt32 in [0, 1, 2] {
  fixed.clamp = clamp
  let expected = Float(clamp == 0 ? 3 : clamp) * 22.75
  [first, rest].withUnsafeBufferPointer { runs in
    content.withUnsafeBufferPointer { bytes in
      let worker = cached.measure(runs, fixed, bytes, 320)
      var direct = ExactSceneMetrics()
      measureStyledTextMac(runs.baseAddress, 2, &fixed, bytes.baseAddress, bytes.count, 320, &direct)
      precondition(worker.height == expected && direct.height == expected,
        "clamp \(clamp): worker \(worker.height), direct \(direct.height), expected \(expected)")
    }
  }
}

func measureRange(_ offset: UInt32, _ count: UInt32) -> ExactSceneMetrics {
  var run = ExactSceneMeasureRun()
  run.style.size = 14
  run.text_offset = offset
  run.text_count = count
  var paragraph = ExactSceneMeasureParagraph()
  paragraph.strut.line_height_set = 1
  paragraph.strut.line_height = 22.75
  var metrics = ExactSceneMetrics()
  let bytes = Array("a.b".utf8)
  measureStyledTextMac(&run, 1, &paragraph, bytes, bytes.count, 320, &metrics)
  return metrics
}
let empty = measureRange(0, 0)
let dot = measureRange(1, 1)
assert(empty.width == 0 && dot.width > 0)
assert(empty.height == 22.75 && dot.height == 22.75)
assert(bitsEq(empty, measureRange(.max, 1)), "an invalid range must remain empty")

// Fitted labels and width-specific labels share the 4,096-entry limit.
let mixed = WorkerCoreTextMeasurer()
func fillLabels() {
  for index in 0...4096 {
    _ = runOne(mixed, "Label \(index)", size: 14, weight: 400, family: 0, slant: 0, spacing: 0,
               lh: nil, ws: 0, clamp: 1, offer: index.isMultiple(of: 2) ? 320 : 10)
  }
}
fillLabels()
macLabelCalls = 0
fillLabels()
assert(macLabelCalls > 0, "retained more than 4,096 short labels")

print("Verified \(checked) CoreText width-toggle parity cases + cache hit invariants")
"#;
    fs::write(dir.join("main.swift"), harness).expect("write main.swift");

    let run = || {
        let bin = dir.join("parity");
        let compile = Command::new("swiftc")
            .args(["-Onone", "-import-objc-header"])
            .arg(dir.join("bridge.h"))
            .args(["-framework", "AppKit", "-framework", "CoreText"])
            .args(["-framework", "Foundation"])
            .args(
                [
                    "CoreTextMeasure",
                    "TextMeasure",
                    "TextBox",
                    "FittingWidth",
                    "NarrowestWidths",
                    "Scene",
                    "main",
                ]
                .map(|name| dir.join(format!("{name}.swift"))),
            )
            .arg("-o")
            .arg(&bin)
            .output()
            .expect("spawn swiftc");
        assert!(
            compile.status.success(),
            "swiftc failed:\n{}",
            String::from_utf8_lossy(&compile.stderr)
        );
        Command::new(&bin).output().expect("run parity binary")
    };
    let passed = run();

    // Without the shared rule, no measurer passes the table. Without its hooks, the worker
    // measures a pill's record as text.
    let seed = |file: &str, find: &str, replace: &str| {
        let source = fs::read_to_string(dir.join(file)).unwrap();
        assert!(source.contains(find), "{file}: {find}");
        fs::write(dir.join(file), source.replace(find, replace)).unwrap();
    };
    seed(
        "CoreTextMeasure.swift",
        "(offer.sign == .plus || nowrap || preserveNoWrap)",
        "true",
    );
    seed(
        "TextMeasure.swift",
        "fittingWidth(offer, label, p.wrap, &breaks)",
        "offer",
    );
    seed(
        "CoreTextMeasure.swift",
        "!holdsAtom(runs, bytes) && runs.count == 1",
        "runs.count == 1",
    );
    seed(
        "CoreTextMeasure.swift",
        "let part = atomRun(",
        "let part = (",
    );
    let refused = run();
    let _ = fs::remove_dir_all(&dir);
    assert!(
        passed.status.success(),
        "parity test failed with {}\n{}",
        passed.status,
        String::from_utf8_lossy(&passed.stderr)
    );
    let faults = String::from_utf8_lossy(&refused.stderr);
    for measurer in ["main thread", "off-main", "default worker"] {
        for case in ["latin", "Japanese without spaces", "a soft hyphen"] {
            let fault = format!("{measurer}: {case} measured");
            assert!(faults.contains(&fault), "missed {fault}:\n{faults}");
        }
    }
    for case in ["a pill", "text and a pill", "the longest piece"] {
        let fault = format!("off-main: {case} measured");
        assert!(faults.contains(&fault), "missed {fault}:\n{faults}");
    }
    print!("{}", String::from_utf8_lossy(&passed.stdout));
}
