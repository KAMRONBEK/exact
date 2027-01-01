//! Labels, paragraphs, editors and the worker agree on the lines of a font with a gap.

use super::{compile_swift_with, repo_root, HARNESS};
use exact_apple_tool::simulator::{simctl, simctl_output, Simulator};
use std::fs;
use std::path::PathBuf;

const MEASURE: usize = 1;
const LABELS: usize = 2;
const WORKER: usize = 3;
const HOOK: usize = 4;
const EDITOR: usize = 6;

fn line_sources(entry: &str) -> [String; 8] {
    let read = |name: &str| fs::read_to_string(repo_root().join("apple").join(name)).unwrap();
    let worker = read("worker/CoreTextMeasure.swift");
    let host = worker
        .find("private final class WorkerHostAssocKey")
        .unwrap();
    let hooks = worker
        .find("@inline(__always) private func workerLabelText")
        .unwrap();
    [
        ["TextMeasurement", "FittingWidth"]
            .map(|name| read(&format!("swift/{name}.swift")))
            .join("\n"),
        read("swift/TextMeasureTypography.swift"),
        [
            "swift/Typography",
            "swift/TextBox",
            "swift/TextSelectionLayout",
            "fonts/LineHeight",
            "fonts/NormalBox",
            "fonts/LayoutLines",
            "fonts/EditorLines",
            "fonts/NormalLine",
            "fonts/LineRoom",
        ]
        .map(|name| read(&format!("{name}.swift")))
        .join("\n"),
        [&worker[..host], &worker[hooks..]].concat(),
        [
            "import UIKit\n",
            &read("worker/NormalLine.swift"),
            &read("worker/PrewrapHints.swift"),
            &read("worker/LineRoom.swift"),
        ]
        .concat(),
        read("swift/TextStyle.swift"),
        ["GrowingTextArea", "Field", "InsetTextField"]
            .map(|name| {
                let source = read(&format!("swift/{name}.swift"));
                let end = if name == "Field" {
                    "/// Fields and text areas"
                } else {
                    "extension SessionView"
                };
                source.split_once(end).unwrap().0.to_owned()
            })
            .join("\n"),
        [
            &HARNESS.replace("static func main() {", entry),
            include_str!("NaturalLines.swift"),
            include_str!("LineGap.swift"),
            include_str!("MixedLines.swift"),
            include_str!("LineRoom.swift"),
            include_str!("../../../tests/swift/NarrowestWidths.swift"),
        ]
        .concat(),
    ]
}

fn reader_files(tmp: &tempfile::TempDir, mut sources: [String; 8]) -> Vec<PathBuf> {
    sources[7] += include_str!("../../../tests/swift/ReaderLines.swift");
    let mut files = Vec::new();
    for (n, source) in sources.iter().enumerate() {
        let path = tmp.path().join(format!("Source{n}.swift"));
        fs::write(&path, source).unwrap();
        files.push(path);
    }
    let apple = repo_root().join("apple");
    for file in [
        "fonts/ReaderLayout",
        "fonts/AtomPill",
        "fonts/NoAtomPress",
        "fonts/ShownWords",
        "fonts/RunRoom",
        "selection/ParagraphStorage",
        "selection/SelectableParagraph",
        "selection/NoParagraphLinks",
    ] {
        let path = apple.join(format!("{file}.swift"));
        let copy = tmp.path().join(path.file_name().unwrap());
        fs::copy(path, &copy).unwrap();
        files.push(copy);
    }
    files
}

#[test]
#[ignore = "checks the font sources of embedded labels and fields on iOS"]
fn embedded_fonts_without_a_text_area() {
    let lines = |view: &str| {
        let plan = contract::compile(&format!("component App:\n  view:\n    {view}\n")).unwrap();
        exact_apple_tool::build::native_session::Host::default()
            .field()
            .native_hints()
            .command_drain()
            .text_styles()
            .typography()
            .emit(&plan)
            .unwrap()
            .required_sources
            .into_iter()
            .filter(|path| path.ends_with("NormalBox.swift") || path.ends_with("NormalLine.swift"))
            .collect::<Vec<_>>()
    };
    assert!(lines(r#"text "Heading""#).is_empty());
    let fonts = lines(r#"text "Heading" font-family="Arial, sans-serif""#);
    assert_eq!(
        fonts,
        lines(r#"input aria-label="Name" font-family="Arial, sans-serif""#)
    );
    assert_eq!(fonts.len(), 2, "{fonts:?}");
    let tmp = tempfile::tempdir().unwrap();
    let (header, scene) =
        exact_apple_tool::build::scene_headers(false, false, true, true, false, false);
    let bridge = tmp.path().join("Scene.h");
    let swift = tmp.path().join("Scene.swift");
    fs::write(&bridge, header).unwrap();
    fs::write(&swift, scene).unwrap();
    let probe = tmp.path().join("Probe.swift");
    fs::write(
        &probe,
        r#"import UIKit
@main struct Probe {
  static func main() {
    let font = UIFont(name: "ArialMT", size: 64)!
    let expected = font.ascender.rounded() - font.descender.rounded() + font.leading.rounded()
    let label = NSAttributedString(string: "Name", attributes: [.font: font])
    precondition(normalLineHeight(label, font) == expected)
    precondition(normalLineHeight(font, "Name") == expected)
    print("PASS")
  }
}"#,
    )
    .unwrap();
    let bin = tmp.path().join("probe");
    compile_swift_with(&[], &[&bridge, &swift, &probe, &fonts[0], &fonts[1]], &bin);
    let sim = Simulator::fresh_named("embedded-fonts").unwrap();
    assert!(simctl(&["spawn", &sim.id, bin.to_str().unwrap()])
        .unwrap()
        .contains("PASS"));
}

#[test]
#[ignore = "compares wrapped labels and selectable text with system text on the simulator"]
fn font_leading_matches_system_text() {
    let mut sources = line_sources(
        r#"static func main() {
    checkFontLeading()
    print("LEADING_PASSED")
    exit(0)"#,
    );
    sources[7] += include_str!("FontLeading.swift");
    sources[HOOK] += include_str!("../../../vertical/VerticalText.swift");
    sources[HOOK] += include_str!("../../../vertical/UIKitColumns.swift");
    sources[HOOK] += &exact_apple_tool::build::font_leading_swift(true);
    let tmp = tempfile::tempdir().unwrap();
    let mut files = reader_files(&tmp, sources);
    files.push(repo_root().join("apple/text-size/TextSizeCategory.swift"));
    let bin = tmp.path().join("leading");
    let paths: Vec<_> = files.iter().map(PathBuf::as_path).collect();
    let sim = Simulator::named("font-leading").unwrap();
    let run = || {
        compile_swift_with(&["TYPOGRAPHY", "FIELD"], &paths, &bin);
        simctl(&["spawn", &sim.id, bin.to_str().unwrap()])
    };
    let output = run().unwrap();
    assert!(output.contains("LEADING_PASSED"), "{output}");
    let source = fs::read_to_string(paths[HOOK]).unwrap();
    let seed = source.replace("let loose = bits & 0x8000 != 0", "let loose = false");
    assert_ne!(source, seed);
    fs::write(paths[HOOK], seed).unwrap();
    let failure = run().expect_err("loose leading lost").to_string();
    assert!(failure.contains("FAIL: leading "), "{failure}");
}

#[test]
#[ignore = "reads label and selectable text pixels on the simulator"]
fn inline_and_selectable_line_boxes() {
    let sources = line_sources(
        r#"static func main() {
    let failures = checkReaderLines()
    for failure in failures { print("FAIL:", failure) }
    if failures.isEmpty { print("READERS_PASSED") }
    exit(0)"#,
    );
    let tmp = tempfile::tempdir().unwrap();
    let files = reader_files(&tmp, sources);
    let bin = tmp.path().join("readers");
    let paths: Vec<_> = files.iter().map(PathBuf::as_path).collect();
    let sim = Simulator::named("line-gap-inline").unwrap();
    let run = || {
        compile_swift_with(&["TYPOGRAPHY", "FIELD"], &paths, &bin);
        simctl(&["spawn", &sim.id, bin.to_str().unwrap()]).unwrap()
    };
    let output = run();
    assert!(output.contains("READERS_PASSED"), "{output}");
    for (file, find, replace, expected) in [
        (
            "SelectableParagraph",
            " && white != SceneKernelWhiteSpace.pre.rawValue",
            "",
            "pre wrapped",
        ),
        (
            "SelectableParagraph",
            "if storage.length > 0",
            "if false",
            "changing clamp",
        ),
        (
            "SelectableParagraph",
            "wrap ? .byWordWrapping : mode",
            "mode",
            "two lines at 90",
        ),
        (
            "ReaderLayout",
            "let leading = !enabled && !fixed",
            "let leading = !enabled",
            "two lines at 120",
        ),
        (
            "Source2",
            "lineAdvances(text.attributedSubstring(from: row), within: container.size.width)",
            "text.attributedSubstring(from: row)",
            "clamped pill",
        ),
        (
            "ReaderLayout",
            "box.below - readerDescent(descent)",
            "0",
            "reader plain",
        ),
        (
            "ReaderLayout",
            "if wraps && white",
            "if false && white",
            "prewrap reader",
        ),
        (
            "ReaderLayout",
            "{ wraps = false }",
            "{ wraps = true }",
            "nowrap reader",
        ),
        (
            "SelectableParagraph",
            "resizeReader(textLayoutManager)",
            "",
            "wrapped at 240",
        ),
        (
            "SelectableParagraph",
            "setReaderLayout(self, false)",
            "",
            "recycled reader",
        ),
    ] {
        let path = tmp.path().join(format!("{file}.swift"));
        let original = fs::read_to_string(&path).unwrap();
        let seed = original.replace(find, replace);
        assert_ne!(seed, original, "{find}");
        fs::write(&path, seed).unwrap();
        let output = run();
        assert!(output.contains(&format!("FAIL: {expected}")), "{output}");
        fs::write(path, original).unwrap();
    }
}

#[test]
#[ignore = "reads vertical columns from a UIKit label on the simulator"]
fn vertical_japanese_preview() {
    let mut sources = line_sources("static func main() {\n    verticalPreview()");
    sources[7] += include_str!("VerticalPreview.swift");
    let apple = repo_root().join("apple");
    sources[HOOK] += &fs::read_to_string(apple.join("vertical/VerticalText.swift")).unwrap();
    sources[HOOK] += &fs::read_to_string(apple.join("vertical/UIKitColumns.swift")).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let paths: Vec<_> = sources
        .iter()
        .enumerate()
        .map(|(n, source)| {
            let path = tmp.path().join(format!("Source{n}.swift"));
            fs::write(&path, source).unwrap();
            path
        })
        .collect();
    let bin = tmp.path().join("columns");
    let files: Vec<_> = paths.iter().map(PathBuf::as_path).collect();
    let sim = Simulator::fresh_named("w3-vertical-ios").unwrap();
    let run = || {
        compile_swift_with(&["TYPOGRAPHY", "FIELD"], &files, &bin);
        simctl(&["spawn", &sim.id, bin.to_str().unwrap()])
    };
    let readings = run().unwrap();
    assert!(readings.contains("VERTICAL_PASSED"), "{readings}");

    for (at, find, replace, expected) in [
        (
            HOOK,
            "columns.layout.draw(ctx, in: rect, flush: columns.flush)",
            "",
            "vertical column",
        ),
        (
            WORKER,
            "let vertical = usesColumns(paragraph)",
            "let vertical = false",
            "vertical size",
        ),
        (
            LABELS,
            "setColumns(label, 0, nil)",
            "",
            "recycled horizontal label",
        ),
    ] {
        let seed = sources[at].replace(find, replace);
        assert_ne!(seed, sources[at], "{find}");
        fs::write(&paths[at], seed).unwrap();
        let failure = run().expect_err(find).to_string();
        assert!(failure.contains(&format!("FAIL: {expected}")), "{failure}");
        fs::write(&paths[at], &sources[at]).unwrap();
    }
}

#[test]
#[ignore = "uses a dedicated iOS simulator for UIKit measurement and pixel readback"]
fn every_line_has_the_height_that_its_fonts_give() {
    let sources = line_sources("static func main() {\n    lineGaps()");
    let tmp = tempfile::tempdir().unwrap();
    let sim = Simulator::fresh_named("line-gap").expect("owned simulator");
    let run = |flags: &[&str], changed: Option<(usize, String)>| {
        let paths: Vec<PathBuf> = (0..sources.len())
            .map(|n| tmp.path().join(format!("Source{n}.swift")))
            .collect();
        for (n, path) in paths.iter().enumerate() {
            let seeded = changed.as_ref().filter(|(at, _)| *at == n).map(|(_, s)| s);
            fs::write(path, seeded.unwrap_or(&sources[n])).unwrap();
        }
        let bin = tmp.path().join("line_gap");
        let files: Vec<_> = paths.iter().map(PathBuf::as_path).collect();
        compile_swift_with(flags, &files, &bin);
        simctl(&["spawn", &sim.id, bin.to_str().unwrap()])
    };
    let text = &["TYPOGRAPHY", "FIELD"][..];
    for flags in [text, &["TYPOGRAPHY", "FIELD", "NATIVE_HINTS"]] {
        let passed = run(flags, None).expect("labels, editors and the worker agree");
        assert!(passed.contains("LINE_GAP_PASSED"), "{passed}");
    }

    for (at, find, replace, expected) in [
        (
            MEASURE,
            "if minimum { metrics.width = width }",
            "",
            "FAIL: editor width",
        ),
        (
            LABELS,
            "if font.leading > 0 { editor.textLayoutManager?",
            "if true { editor.textLayoutManager?",
            "FAIL: editor fit",
        ),
        (
            LABELS,
            "ceil(ink.maxY) + headroom",
            "box.above",
            "FAIL: editor ink",
        ),
        (
            EDITOR,
            "editorFallback(textLayoutManager, fallback)",
            "editorFallback(textLayoutManager, fallback && hints?.content_sizing == 1)",
            "FAIL: fixed text area lost a tall line under padding",
        ),
        (
            EDITOR,
            "(hints?.markdown ?? 0)",
            "hints?.markdown",
            "FAIL: fixed text area missing hints",
        ),
        (
            EDITOR,
            "hints?.content_sizing == 1 && lineRoom",
            "lineRoom",
            "FAIL: fixed text area overrode authored height",
        ),
        (
            EDITOR,
            "editorFallback(",
            "ignoreFallback(",
            "FAIL: text area",
        ),
        (
            LABELS,
            "guard box != own else { return }",
            "guard box != own, row.length == text.length else { return }",
            "FAIL: text area wrapped",
        ),
        (
            LABELS,
            "CTTypesetterSuggestLineBreak(typesetter, start, limit)",
            "text.length - start",
            "FAIL: text area wrapped",
        ),
        (MEASURE, " && p.field < 2", "", "FAIL: text area breaks"),
        (
            HOOK,
            "paragraph.field < 2 && ",
            "",
            "FAIL: text area breaks",
        ),
        (
            EDITOR,
            "height = ceil(ink.maxY) - font.descender",
            "height = 0",
            "FAIL: input cuts",
        ),
        (
            EDITOR,
            "if rise > 0 { size.height = normalHeight }",
            "",
            "FAIL: input resized",
        ),
        (
            EDITOR,
            ".offsetBy(dx: 0, dy: -rise)",
            "",
            "FAIL: input baseline moved",
        ),
        (
            EDITOR,
            ".offsetBy(dx: 0, dy: -rise / 2)",
            "",
            "FAIL: input baseline moved",
        ),
        (
            EDITOR,
            "guard markedTextRange == nil, let font else",
            "guard let font else",
            "FAIL: input changed marked text",
        ),
        (
            EDITOR,
            "empty ? placeholder :",
            "empty ? (isSecureTextEntry ? nil : placeholder) :",
            "FAIL: password placeholder",
        ),
        (
            EDITOR,
            "(self as? FittedField)?.resetLine()",
            "",
            "FAIL: recycled input kept tall marks",
        ),
        (
            EDITOR,
            "if line.update == .deferred { resetLine() }",
            "",
            "FAIL: input reused the old font or padding",
        ),
        (
            EDITOR,
            "var contentInsets = UIEdgeInsets.zero {",
            "var contentInsets = UIEdgeInsets.zero { didSet { clipsToBounds = true }",
            "FAIL: input cuts",
        ),
        (
            LABELS,
            "CTFontGetLeading(font) > 0",
            "CTFontGetLeading(font) > 99",
            "FAIL: line gap over",
        ),
        (
            LABELS,
            "label.font, line, label",
            "label.font, height, label",
            "FAIL: line gap drew",
        ),
        (
            LABELS,
            "strutted(paragraph, platformFont(id), white)",
            "paragraph",
            "FAIL: mixed line",
        ),
        (
            LABELS,
            "if line == nil && !section { content = strutted(content, label.font, white) }",
            "",
            "FAIL: mixed line",
        ),
        (
            LABELS,
            "return lines.draw(rect.origin)",
            "",
            "FAIL: mixed line",
        ),
        (
            LABELS,
            "fonts.contains(where: needsLineBox)",
            "false",
            "FAIL: mixed line",
        ),
        (
            LABELS,
            "container.maximumNumberOfLines > 0, ",
            "false, ",
            "FAIL: mixed line",
        ),
        (
            LABELS,
            "baselineOffset.pointee = box.above",
            "",
            "FAIL: mixed line",
        ),
        (
            LABELS,
            "usesFontLeading = height == 0",
            "usesFontLeading = true",
            "FAIL: text area",
        ),
        (
            LABELS,
            "guard height > 0, height ==",
            "guard height < 0, height ==",
            "FAIL: text area",
        ),
        (
            LABELS,
            ") ?? normalLineHeight(font)",
            ")",
            "FAIL: line gap below",
        ),
        (
            MEASURE,
            "let own = p.field == 1",
            "let own = false",
            "FAIL: field 1",
        ),
        (
            WORKER,
            "return trimWorkerMetrics(paragraph, metrics, resolveFont(paragraph.strut))",
            "return metrics",
            "FAIL: worker trim",
        ),
        (
            LABELS,
            "(label.attributedText, label.numberOfLines) = (content, numberOfLines)",
            "(label.attributedText, label.numberOfLines) = (content, numberOfLines)
             label.lineBreakMode = .byTruncatingTail",
            "FAIL: projected lines",
        ),
        (
            WORKER,
            "field: paragraph.field)\n          if",
            "field: 0)\n          if",
            "FAIL: field",
        ),
        (
            WORKER,
            "ctFont, field: paragraph.field == 1",
            "ctFont, field: false",
            "FAIL: field",
        ),
        (
            MEASURE,
            "paragraph = strutted(paragraph, resolveFont(p.strut), p.whitespace)",
            "",
            "FAIL: mixed line",
        ),
        (
            HOOK,
            "text = strutted(content, strut)",
            "",
            "FAIL: worker mixed line",
        ),
        (
            WORKER,
            "clamp == 0 && !boxes",
            "clamp == 0",
            "FAIL: worker mixed line",
        ),
        (
            WORKER,
            "boxes && oneLine ? 1_000_000 : maxW",
            "maxW",
            "FAIL: one line of mixed text",
        ),
        (
            WORKER,
            "first = box.above",
            "first = baseAscender",
            "FAIL: worker mixed line",
        ),
        (
            WORKER,
            "spacing, lineHeight: height",
            "spacing",
            "FAIL: worker line height",
        ),
        (
            WORKER,
            "floor((fixedLH + a.rounded() - d.rounded()) / 2)",
            "a + (fixedLH - a - d) / 2",
            "FAIL: worker line gap over",
        ),
        (
            HOOK,
            "func workerNormalLine",
            "func unusedLine",
            "FAIL: worker line gap over",
        ),
        (
            WORKER,
            "(offer.sign == .plus || nowrap || preserveNoWrap)",
            "true",
            "FAIL: off-main: latin",
        ),
        (
            WORKER,
            "wrap: offer == 0 ? paragraph.wrap : 0",
            "wrap: 0",
            "FAIL: off-main: one word",
        ),
        (
            HOOK,
            "func workerParagraph",
            "func unusedParagraph",
            "FAIL: off-main: a pre-wrapped path",
        ),
        (
            MEASURE,
            "paragraph, gap)",
            "paragraph, 0)",
            "FAIL: line room over",
        ),
        (
            LABELS,
            "paragraphText(content, white), gap)",
            "paragraphText(content, white), 0)",
            "FAIL: line room drew",
        ),
        (
            LABELS,
            "spaceLines(paragraph, gap)",
            "spaceLines(paragraph, 0)",
            "FAIL: line room drew",
        ),
        (
            LABELS,
            "? wholeLines(fit, line, gap)",
            "? wholeLines(fit, line, 0)",
            "FAIL: line room drew",
        ),
        (
            LABELS,
            "fixedLine(height) ?? normalLineHeight(font)",
            "height ?? normalLineHeight(font)",
            "FAIL: line room between",
        ),
        (
            LABELS,
            "?.lineSpacing = lineRoom(height)",
            "?.lineSpacing = 0",
            "FAIL: text area with room",
        ),
        (
            LABELS,
            "? nil : CGFloat(line) / 64",
            "? nil : nil",
            "FAIL: line room over",
        ),
        (
            WORKER,
            "if gap > 0 {",
            "if false {",
            "FAIL: worker line room",
        ),
        (
            WORKER,
            "lines + gap * CGFloat(n - 1)",
            "lines",
            "FAIL: worker line room",
        ),
        (
            MEASURE,
            "minimum ? width : Float(measured.width)",
            "Float(measured.width)",
            "FAIL: main thread: a clamp that hides it",
        ),
    ] {
        let seed = sources[at].replace(find, replace);
        assert_ne!(seed, sources[at], "{find}");
        let failure = run(text, Some((at, seed)))
            .expect_err("a changed line gap")
            .to_string();
        assert!(failure.contains(expected), "{find}: {failure}");
    }
}

#[test]
#[ignore = "reads selection handles and the pasteboard on the simulator"]
fn vertical_selection() {
    let mut sources = line_sources("static func main() {\n    UIApplicationMain(CommandLine.argc, CommandLine.unsafeArgv, nil, NSStringFromClass(ReaderWindow.self))");
    sources[7] += include_str!("VerticalSelection.swift");
    let source = include_str!("../fields/paragraph.contract")
        .replace("text passage", r#"text passage writing-mode="vertical-rl""#);
    let plan = contract::compile(&source).unwrap();
    let embedded = exact_apple_tool::build::native_session::Host::default()
        .appearance()
        .heading()
        .text_styles()
        .typography()
        .button()
        .native_hints()
        .command_drain()
        .emit(&plan)
        .unwrap();
    let apple = repo_root().join("apple");
    let tmp = tempfile::tempdir().unwrap();
    let mut paths: Vec<_> = sources
        .iter()
        .enumerate()
        .map(|(n, source)| {
            let path = tmp.path().join(format!("Source{n}.swift"));
            fs::write(&path, source).unwrap();
            path
        })
        .collect();
    // The harness supplies the scene and label presenters. Compile the reader
    // and its menu from the sources selected for the embedded app.
    paths.push(apple.join("swift/TextSelection.swift"));
    for path in embedded.required_sources {
        if path.starts_with(apple.join("vertical"))
            || path.starts_with(apple.join("selection"))
            || path.ends_with("ActionButtons.swift")
        {
            let copy = tmp.path().join(path.file_name().unwrap());
            fs::copy(path, &copy).unwrap();
            paths.push(copy);
        }
    }
    let bundle = tmp.path().join("Reader.app");
    fs::create_dir(&bundle).unwrap();
    let id = "org.example.VerticalReader";
    fs::write(
        bundle.join("Info.plist"),
        format!(
            r#"<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>{id}</string>
<key>CFBundleExecutable</key><string>Reader</string>
<key>CFBundleVersion</key><string>1</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>UIDeviceFamily</key><array><integer>1</integer><integer>2</integer></array>
<key>UIApplicationSceneManifest</key><dict/>
<key>UILaunchScreen</key><dict/>
</dict></plist>"#
        ),
    )
    .unwrap();
    let bin = bundle.join("Reader");
    let files: Vec<_> = paths.iter().map(PathBuf::as_path).collect();
    let sim = Simulator::fresh_named("f3-vertical-select-ios").unwrap();
    let run = || {
        compile_swift_with(&["TYPOGRAPHY", "FIELD", "NATIVE_HINTS"], &files, &bin);
        simctl(&["install", &sim.id, bundle.to_str().unwrap()]).unwrap();
        let output = simctl_output(
            &["launch", "--console", &sim.id, id],
            std::time::Duration::from_secs(30),
        )
        .unwrap();
        String::from_utf8([output.stdout, output.stderr].concat()).unwrap()
    };
    let output = run();
    assert!(output.contains("SELECTION_PASSED"), "{output}");
    for (file, find, replacement, expected) in [
        (
            "SelectableParagraph",
            "if prewrapJoins(",
            "if false && prewrapJoins(",
            "breaks at 280",
        ),
        (
            "ColumnSelection",
            "CGFloat(index) * step",
            "CGFloat(index) * 0",
            "column positions",
        ),
        (
            "ColumnSelection",
            "input.selectedTextRange = span",
            "",
            "drag down",
        ),
        (
            "ColumnReader",
            "clearColumns()\n      return super.formatted",
            "clearColumns()\n      selectedRange = NSRange()\n      return super.formatted",
            "horizontal restoration",
        ),
    ] {
        let path = tmp.path().join(format!("{file}.swift"));
        let original = fs::read_to_string(&path).unwrap();
        let seed = original.replace(find, replacement);
        assert_ne!(seed, original);
        fs::write(&path, seed).unwrap();
        let output = run();
        assert!(output.contains(&format!("FAIL: {expected}")), "{output}");
        fs::write(path, original).unwrap();
    }
}
