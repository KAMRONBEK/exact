use super::*;
use crate::projection::styles;
use contract_lower::{tags::AttrTarget, vocab};

fn sample(name: &str, target: AttrTarget) -> Option<String> {
    let value = match name {
        // A button owns hit slop. SwipeActions supplies swipeTrailing.
        "swipeTrailing" => return None,
        _ if name.starts_with("-exact-hit-slop") => return None,
        "columns" => r#""2""#,
        "-exact-additional-safe-area" => r#""2px""#,
        "-exact-safe-area-ignore" => r#""container""#,
        "-exact-safe-area" => r#""none" navigationKey="safe""#,
        "-exact-scroll-edge-effect" => r#""soft""#,
        "-exact-scroll-edge-effect-style" => r#""top soft""#,
        "-exact-sizing-titles" => r#"["Yes","No"]"#,
        "-exact-symbol-palette" | "-exact-glass-tint" => r#""red""#,
        "-exact-translate-velocity" => r#""10 0""#,
        "-exact-mode" => r#""density=roomy""#,
        "-exact-press-opacity" => "0.5",
        "title" => r#""View""#,
        "role" => r#""group""#,
        "aria-actions" => r#""read" role="group" a11y-merge=true"#,
        "aria-details" => r#""history" role="group" a11y-merge=true"#,
        "aria-roledescription" => r#""sample" role="group""#,
        "aria-rowcount" | "aria-colcount" => r#"2 role="grid""#,
        "aria-rowindex" | "aria-colindex" => r#"2 role="row""#,
        "aria-multiselectable" | "aria-readonly" => r#"true role="grid""#,
        "aria-posinset" | "aria-setsize" => r#"2 role="listitem""#,
        "position-anchor" => r#""--item" popover="auto""#,
        "position-area" => r#""top span-all" popover="auto""#,
        "position-try-fallbacks" => r#""flip-inline, flip-block" popover="auto""#,
        "timeline-scope" => r#""--arrival""#,
        "animation-name" => r#""probe""#,
        "animation-direction" => r#""reverse""#,
        "animation-delay" | "animation-duration" => r#""1s""#,
        "animation-fill-mode" => r#""both""#,
        "animation-timing-function" => r#""linear""#,
        "animation-iteration-count" => "2",
        "animation-play-state" => r#""paused""#,
        "scroll-timeline" | "view-timeline" => r#""--feed y""#,
        "column-count" | "column-rule-width" => "2",
        "text-decoration" => r#""underline""#,
        "text-box-edge" => r#""cap alphabetic""#,
        "text-box" => r#""trim-both cap alphabetic""#,
        "vertical-align" => r#""middle""#,
        "font" => r#""-apple-system-headline""#,
        "-webkit-text-stroke" => r#""1px red""#,
        "color-scheme" => r#""dark""#,
        "color" => r#""color(display-p3 1 0 0)""#,
        "padding" => r#""env(viewport-segment-width 0 0, 10px)""#,
        "translate" => r#""10px 20px""#,
        "-exact-layout-transition" => r#""120ms ease""#,
        "-exact-exit-animation" => r#""probe 1s""#,
        "-exact-animation-start-time" => "1",
        "-exact-view-that-fits" => r#""horizontal""#,
        "-exact-drag-timeline" => r#""none""#,
        "font-weight" => "700",
        "aria-live" => r#""polite""#,
        "aria-current" => r#""page""#,
        "aria-orientation" => r#""horizontal""#,
        "aria-invalid" => r#""true""#,
        "aria-sort" => r#""ascending""#,
        "aria-keyshortcuts" => r#""Control+K""#,
        "anchor-name" => r#""--item""#,
        "app-region" => r#""drag""#,
        "inputmode" => r#""text""#,
        "speak-as" => r#""spell-out""#,
        "dropAccept" => r#"".csv" drop=again"#,
        "intersect-margin" => r#""2px""#,
        "navigationPresentation" => r#""sheet" navigationKey="sheet" navigationDetent="large""#,
        "navigationDetent" => r#""large""#,
        _ => match target {
            AttrTarget::Styles([id, ..]) => {
                if let styles::Disposition::Print(printer) = styles::disposition(*id) {
                    let mut values = projection::style_values(*id, printer);
                    let at = usize::from(printer != styles::Printer::Length && values.len() > 1);
                    return Some(values.remove(at).0);
                }
                return Some(
                    vocab::authored_names(*id)
                        .first()
                        .map_or_else(|| "1".into(), |v| format!("{v:?}")),
                );
            }
            AttrTarget::Flex => "1",
            AttrTarget::Shorthand => r#""1px solid red""#,
            AttrTarget::Prop(id) | AttrTarget::InvertedBoolProp(id) => {
                return projection::view_value(id);
            }
            _ => return None,
        },
    };
    Some(value.to_owned())
}

#[test]
fn shared_view_properties_load_in_a_fresh_server() {
    // Compilation links grammars for the lifetime of the process. The host starts without them.
    const PIN: &str = "EXACT_SHARED_VIEW_PIN";
    if let Some(pin) = std::env::var_os(PIN) {
        let server = load_public_at(
            Path::new("site"),
            Path::new("private"),
            pin.to_str().unwrap(),
            &["lookup"],
            "https://shop.example",
        )
        .unwrap();
        let page = ask(&server, LIMITS, |_| Ok(json!({"title":"Seven"})));
        assert_eq!(page.status, 200, "{:?}", page.refusal);
        std::fs::write("answer.html", page.html).unwrap();
        return;
    }

    let source = edit(&[
        ("component App:", "keyframes probe:\n  to opacity=1\nstyle Scope:\n  timeline-scope=\"--arrival\"\ncomponent App:"),
        ("      if open:", r#"      view class=Scope data-place="entry"
      text "Label" id="target"
      button "Read" id="read" press=again
      dl id="history":
        dt:
          text "Label"
        dd:
          text "Info"
      if open:"#),
    ]);
    let (before, after) = source.split_once("      if open:").unwrap();
    let design = "forma pins\n\naxes\n  density = compact | roomy\n\ntheme\n  ink = #112233 scheme=fixed\n    when density=roomy: #aabbcc\n";
    let mut manifest: Json = serde_json::from_str(MANIFEST).unwrap();
    manifest["data"] = json!(["place"]);
    let app = app_of(
        &manifest.to_string(),
        &source,
        &[("app.ts", APP), ("app.forma", design)],
    );
    let site = release_at(app.path(), app.path().join("site"));

    // One node per spelling. A refusal must identify its row before the next build omits it.
    let mut rows: Vec<_> = vocab::attrs()
        .into_iter()
        .filter_map(|(name, target)| {
            let value = sample(name, target)?;
            Some((
                name,
                format!("      view {name}={value}:\n        text \"Row\"\n"),
            ))
        })
        .collect();
    for name in vocab::attributes("view", &[]) {
        assert!(rows.iter().any(|row| row.0 == name), "no sample for {name}");
    }
    let total = rows.len();
    let first = before.lines().count() + 1;
    let built = loop {
        let views: String = rows.iter().map(|(_, line)| line.as_str()).collect();
        let text = format!("{before}{views}      if open:{after}");
        std::fs::write(app.path().join("app.contract"), text).unwrap();
        let built = build_public(&site, None, &["lookup"]);
        if built.exit_code == 0 {
            break built;
        }
        assert!(!site.out.exists());
        let mut refused = BTreeSet::new();
        for finding in &built.findings {
            if finding.severity != exact_diag::Severity::Error {
                continue;
            }
            let Some(range) = &finding.range else {
                continue;
            };
            let Some(line) = (range.line as usize).checked_sub(first) else {
                continue;
            };
            let index = line / 2;
            let Some(&(name, _)) = rows.get(index) else {
                continue;
            };
            let short = name.strip_prefix("-exact-").unwrap_or(name);
            if finding
                .message
                .replace('_', "-")
                .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
                .any(|word| word.eq_ignore_ascii_case(name) || word.eq_ignore_ascii_case(short))
            {
                refused.insert(index);
            }
        }
        assert!(!refused.is_empty(), "{:?}", built.findings);
        for i in refused.into_iter().rev() {
            rows.remove(i);
        }
    };
    eprintln!(
        "{} admitted, {} refused by name",
        rows.len(),
        total - rows.len()
    );
    let private = &built.result["request_server"];
    std::fs::rename(
        private["path"].as_str().unwrap(),
        app.path().join("private"),
    )
    .unwrap();
    let result = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", std::thread::current().name().unwrap()])
        .env(PIN, private["sha256"].as_str().unwrap())
        .current_dir(app.path())
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    let html = std::fs::read_to_string(app.path().join("answer.html")).unwrap();
    assert!(html.contains(">Seven</h1>"));
    assert!(html.contains("timeline-scope:--arrival;"));
    assert!(html.contains("backdrop-filter:blur(4px);"));
    assert!(html.contains(r#"data-place="entry""#));
}
