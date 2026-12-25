//! Labels, paragraphs, editors and the worker agree on the lines of a font with a gap.

use super::{compile_swift_with, repo_root, HARNESS};
use exact_apple_tool::simulator::{simctl, Simulator};
use std::fs;
use std::path::PathBuf;

const MEASURE: usize = 1;
const LABELS: usize = 2;
const WORKER: usize = 3;
const HOOK: usize = 4;

#[test]
#[ignore = "uses a dedicated iOS simulator for UIKit measurement and pixel readback"]
fn a_font_line_gap_reaches_every_line_but_an_editor_s() {
    let read = |name: &str| fs::read_to_string(repo_root().join("apple").join(name)).unwrap();
    let worker = read("worker/CoreTextMeasure.swift");
    let host = worker
        .find("private final class WorkerHostAssocKey")
        .unwrap();
    let hooks = worker
        .find("@inline(__always) private func workerLabelText")
        .unwrap();
    let sources = [
        ["TextMeasurement", "FittingWidth"]
            .map(|name| read(&format!("swift/{name}.swift")))
            .join("\n"),
        read("swift/TextMeasureTypography.swift"),
        [
            "swift/Typography",
            "swift/TextBox",
            "swift/TextSelectionLayout",
            "fonts/LineHeight",
            "fonts/NormalLine",
        ]
        .map(|name| read(&format!("{name}.swift")))
        .join("\n"),
        [&worker[..host], &worker[hooks..]].concat(),
        [
            "import UIKit\n",
            &read("worker/NormalLine.swift"),
            &read("worker/PrewrapHints.swift"),
        ]
        .concat(),
        read("swift/TextStyle.swift"),
        [
            &HARNESS.replace(
                "static func main() {",
                "static func main() {\n    lineGaps()",
            ),
            include_str!("NaturalLines.swift"),
            include_str!("LineGap.swift"),
            include_str!("../../../tests/swift/NarrowestWidths.swift"),
        ]
        .concat(),
    ];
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
        (LABELS, "font.leading > 0", "font.leading > 99", "FAIL: line gap over"),
        (LABELS, "label.font, line, label", "label.font, height, label", "FAIL: line gap drew"),
        (LABELS, "paragraph = styled(line)", "paragraph = styled(nil)", "FAIL: line gap drew"),
        (LABELS, "height ?? normalLineHeight(font)", "height", "FAIL: line gap below"),
        (LABELS, "if line != next {", "if false {", "FAIL: mixed line gap"),
        (MEASURE, "p.field == 0, ", "", "FAIL: text area"),
        (
            MEASURE,
            "normalLineHeight(paragraph)",
            "normalLineHeight(runs.reduce(into: NSMutableAttributedString()) { $0.append(buildRun($1)) })",
            "FAIL: line gap over",
        ),
        (WORKER, "spacing, lineHeight: sharedLH", "spacing", "FAIL: worker line height"),
        (
            WORKER,
            "floor((fixedLH + a.rounded() - d.rounded()) / 2)",
            "a + (fixedLH - a - d) / 2",
            "FAIL: worker line gap over",
        ),
        (HOOK, "func workerNormalLine", "func unusedLine", "FAIL: worker line gap over"),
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
