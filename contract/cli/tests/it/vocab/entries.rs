//! The entries `vocab` answers for names no table lists: the attributes the
//! compiler consumes itself, and the headings.

use super::*;

#[test]
fn notification_settings_help_names_the_independent_choices() {
    let help = stdout(&vocab(&["notificationSettings"]));
    for term in [
        "authorizationStatus",
        "alertSetting",
        "badgeSetting",
        "without prompting",
    ] {
        assert!(help.contains(term), "{help}");
    }
}

#[test]
fn reminder_help_names_the_linux_host_limits() {
    let help = stdout(&vocab(&["scheduleLocal"]));
    for term in [
        "Linux",
        "app worker",
        "host.linux.updates",
        "notifications.deliver",
    ] {
        assert!(help.contains(term), "{help}");
    }
}

#[test]
fn midi_help_names_the_hosts_of_the_module() {
    for name in ["requestMIDIAccess", "sendMIDI"] {
        let text = stdout(&vocab(&[name]));
        let help = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let hosts = "on the web and in standalone iOS, macOS and Android apps, run `exact module install midi`";
        assert!(help.contains(hosts), "{name}: {text}");
    }
}

#[test]
fn search_tab_help_distinguishes_placement_from_focus() {
    let text = stdout(&vocab(&["search"]));
    let help = text.split_whitespace().collect::<Vec<_>>().join(" ");
    for detail in [
        "With no search field, iOS 26.5 sets the tab apart",
        "iOS 27 and later group it with the other tabs",
        r#"`tabPlacement="separate"`"#,
        "`autofocus` only requests focus",
    ] {
        assert!(help.contains(detail), "missing {detail}: {text}");
    }
}

#[test]
fn screen_lock_help_reports_the_engine_admission_in_both_formats() {
    // LLP 1172.008.001 D2 and D3 admit wake and orientation separately.
    for (name, samples) in [
        (
            "wakelock",
            &[
                "display: none",
                "Standalone UIKit apps and Android keep the display awake",
                "In standalone AppKit apps, a visible window counts",
                "Screen Wake Lock API",
            ][..],
        ),
        (
            "screencapture",
            &[
                "display: none",
                "an empty `column` is enough",
                "Only Android has it so far",
            ][..],
        ),
        (
            "screenbrightness",
            &[
                "The brightest displayed request wins",
                "returns to the person's own setting",
                "Android and standalone iOS apps have it",
            ][..],
        ),
        (
            "orientationlock",
            &[
                "manifest's `orientation`",
                "Standalone UIKit apps and Android turn the window",
                "A web page asks the browser while it is in full screen",
            ][..],
        ),
    ] {
        let text = stdout(&vocab(&[name]));
        let doc: Value = serde_json::from_str(&stdout(&vocab(&[name, "--json"]))).unwrap();
        let note = doc["attribute"]["note"].as_str().unwrap_or_default();
        assert!(samples.iter().all(|s| note.contains(s)), "{doc}");
        assert!(text.contains(note), "{text}");
        // A brightness is a number alone.
        assert_eq!(
            text.contains("\"none\""),
            name != "screenbrightness",
            "{text}"
        );
    }
}

#[test]
fn atom_help_names_the_fields_and_texts_that_draw_atoms() {
    use exact_core_plan::{AdmissionHost, StyleColumn};

    let text = stdout(&vocab(&["atoms", "atomFaces"]));
    let entries: Value =
        serde_json::from_str(&stdout(&vocab(&["--json", "atoms", "atomFaces"]))).unwrap();
    let help = entries[0]["attribute"]["only"].as_str().unwrap();
    assert_eq!(entries[1]["attribute"]["only"], help);
    assert_eq!(text.matches(help).count(), 2, "{text}");

    let source = r#"atom mention prefix="@"
component App:
  state faces: AtomFace[] = []
  view:
    text "@a" markup="markdown" atoms="mention""#;
    let atoms = contract::compile(source).unwrap();
    let faces = contract::compile(&format!("{source} atomFaces=faces")).unwrap();
    for (name, host, column) in [
        ("iOS", AdmissionHost::UIKit, StyleColumn::Ios),
        ("macOS", AdmissionHost::AppKit, StyleColumn::Web),
        ("Android", AdmissionHost::AndroidCanvas, StyleColumn::Web),
    ] {
        let links = exact_core_link::dynamic_images(column);
        let missing = |plan| links.admit_on(host, plan, |_, _| {}).unwrap().missing;
        // A carried string alone cannot draw a pill. Host admission must
        // reject the field even when the underlying engine can store it.
        assert!(missing(&atoms).is_empty(), "{name}");
        assert!(missing(&faces).is_empty(), "{name}");
    }
    let path = std::path::Path::new("app.contract");
    let mut session = contract::CompileSession::new();
    let field = r#"textarea aria-label="Note" value="@a" atoms="mention" atomFaces=faces"#;
    let field = source.replace(r#"text "@a" markup="markdown" atoms="mention""#, field);
    let markdown = format!("{field} markup=\"markdown\"");
    let pressed = field.replace(
        "  view:",
        "  action pressed(e: AtomEvent):\n    faces = []\n  view:",
    ) + " atompress=pressed";
    let nested = source.replace("    text ", "    text:\n      text ") + " atomFaces=faces";
    for (target, source, admitted) in [
        ("ios", source, false),
        ("ios", &format!("{source} atomFaces=faces"), true),
        ("ios", &field, true),
        ("macos", source, false),
        ("macos", &format!("{source} atomFaces=faces"), true),
        ("macos", &field, true),
        ("android", source, false),
        ("android", &format!("{source} atomFaces=faces"), true),
        ("android", &field, true),
        ("android", &markdown, true),
        ("android", &pressed, true),
        ("android", &nested, true),
        ("ios", &nested, true),
        ("web", &field, true),
        ("web", source, true),
    ] {
        session.set_contract_overlay(path, source);
        let result = session.check_target(path, Some(target), &mut Default::default());
        let message = result.err().map(|errors| errors[0].message.clone());
        assert_eq!(message.is_none(), admitted, "{target}: {source}");
        assert!(message.is_none_or(|m| m.contains(target) && m.contains("`atomFaces`")));
    }
    session.set_contract_overlay(path, source);
    let refused = session.check_target(path, Some("linux"), &mut Default::default());
    let message = refused.err().unwrap()[0].message.clone();
    assert!(
        message.contains("target web, iOS, macOS or Android"),
        "{message}"
    );
    for word in [
        "Markdown `text` on the web, iOS, macOS and Android",
        "`textarea` on the web, iOS, macOS and Android",
        "role=\"none\"",
        "Other native targets refuse",
        "end of the text",
        "punctuation",
    ] {
        assert!(help.contains(word), "{help}");
    }
}

#[test]
fn module_tags_distinguish_app_props_from_package_declarations() {
    let one: Value = serde_json::from_str(&stdout(&vocab(&["--json", "exact-map"]))).unwrap();
    let note = one["note"].as_str().unwrap();
    for expected in [
        "app.json's `modules`",
        "direct dependency's exact.json `views`",
        "an app module's other attributes are its props",
        "a package view accepts only its declared props and events",
        "standard box attributes",
        "press, change, hover, focus, blur, keydown, submit, load and message",
    ] {
        assert!(note.contains(expected), "missing {expected}: {note}");
    }
    let all: Value = serde_json::from_str(&stdout(&vocab(&["--json"]))).unwrap();
    assert_eq!(all["notes"]["modules"], note);
    for args in [&["exact-map"][..], &["--all"]] {
        let text = stdout(&vocab(args));
        assert!(text.contains(note), "{args:?}: {text}");
    }
}

#[test]
fn a_scroller_and_a_paragraph_lead_to_what_they_can_hold() {
    let scroll = stdout(&vocab(&["scroll"]));
    assert!(scroll.contains("`contract vocab snap`"), "{scroll}");
    let text = stdout(&vocab(&["text"]));
    assert!(text.contains("`contract vocab rich-text`"), "{text}");
    let snap = stdout(&vocab(&["carousel"]));
    for name in ["scroll-snap-type", "scroll-snap-align", "scroll-snap-stop"] {
        assert!(snap.contains(name), "{name}: {snap}");
    }
}

#[test]
fn compiler_attributes_answer_in_text_json_and_listings() {
    for source in [
        "style Card\n  padding=12\ncomponent App\n  view\n    column class=Card -exact-row-look=\"platform\"\n      text \"a\"\n",
        "component App\n  state on = false\n  action flip(v: bool)\n    on = v\n  view\n    SwitchRow(id=\"a\", checked=on, set=flip)\ncomponent SwitchRow\n  props\n    id: string\n    checked: bool\n    set: action\n  parts\n    switch: control\n  view\n    row\n      input part=\"switch\" type=\"checkbox\" switch testId=id checked=checked change=set aria-label=\"x\"\n",
    ] {
        contract::compile(source).unwrap_or_else(|e| panic!("{e}\n{source}"));
    }
    let all: Value = serde_json::from_str(&stdout(&vocab(&["--json"]))).unwrap();
    let listing = stdout(&vocab(&["--all"]));
    for (name, accepts, rule) in [
        (
            "class",
            "class=(cond ? A : other ? B : none)",
            "node's own attributes win",
        ),
        ("part", "string literal", "parts"),
        ("cardInset", "cardInset=8", "inset-grouped"),
        ("gesture", "gesture=\"tap(taps=2)\"", "swiperight"),
        ("-exact-row-look", "platform", "grouped list"),
        ("-exact-menu-indicator", "visible", "chevron"),
    ] {
        let text = stdout(&vocab(&[name]));
        let one: Value = serde_json::from_str(&stdout(&vocab(&["--json", name]))).unwrap();
        let attr = &one["attribute"];
        assert_eq!(attr["name"], name, "{one}");
        assert_eq!(attr["kind"], "compile-time", "{one}");
        assert!(attr["accepts"].as_str().unwrap().contains(accepts), "{one}");
        assert!(attr["note"].as_str().unwrap().contains(rule), "{one}");
        for key in ["accepts", "only", "note"] {
            assert!(text.contains(attr[key].as_str().unwrap()), "{text}");
        }
        assert!(listing.contains(&format!("  {name} ")), "{name}");
        let listed: Vec<_> = all["attributes"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|a| a["name"] == name)
            .collect();
        assert_eq!(listed, vec![attr], "{name}");
    }
}

#[test]
fn headings_answer_in_text_json_and_listings() {
    let all: Value = serde_json::from_str(&stdout(&vocab(&["--json"]))).unwrap();
    let listing = stdout(&vocab(&["--all"]));
    for level in 1..=6 {
        let name = format!("h{level}");
        contract::compile(&format!("component App\n  view\n    {name} \"Title\"\n")).unwrap();
        let text = stdout(&vocab(&[&name]));
        let one: Value = serde_json::from_str(&stdout(&vocab(&["--json", &name]))).unwrap();
        let tag = &one["tag"];
        assert_eq!(tag["name"], name);
        assert_eq!(tag["node"], "Text");
        assert_eq!(tag["positional"], "text");
        assert_eq!(
            tag["fixedProps"],
            serde_json::json!([
                { "prop": "accessibilityRole", "value": "heading" },
                { "prop": "accessibilityHeadingLevel", "value": level.to_string() },
            ])
        );
        let note = tag["note"].as_str().unwrap();
        assert_eq!(text.trim(), format!("{name}: {note}"));
        assert!(note.contains(&format!(
            "`text \"Title\" role=\"heading\" aria-level={level}`"
        )));
        assert!(listing.contains(&format!("  {name} ")), "{name}");
        let listed: Vec<_> = all["tags"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|t| t["name"] == name)
            .collect();
        assert_eq!(listed, vec![tag], "{name}");
    }
    let many: Value = serde_json::from_str(&stdout(&vocab(&["--json", "h2", "text"]))).unwrap();
    assert_eq!(many[0]["name"], "h2");
    assert_eq!(many[1]["name"], "text");
    for name in ["h0", "h7", "h01", "h+1"] {
        assert!(
            contract::compile(&format!("component App\n  view\n    {name} \"Title\"\n")).is_err()
        );
        assert_eq!(vocab(&[name]).status.code(), Some(1), "{name}");
        assert_eq!(vocab(&["--json", name]).status.code(), Some(1), "{name}");
    }
}

/// LLP 1043.000 §3 D1: the keywords `vocab` lists for a row are those the
/// compiler admits where the attribute is admitted, and the schema's
/// `refused` ones are named as refused, in text and JSON alike; `buttonStyle`
/// lists its names in JSON too.
#[test]
fn listed_keywords_compile_and_refused_ones_are_named() {
    let at = |attr: &str, v: &str| {
        match attr {
        "wrap-flow" => format!("component A\n  view\n    column position=\"relative\"\n      text \"x\"\n      box position=\"absolute\" wrap-flow=\"{v}\" width=40 height=40\n"),
        "user-select" => format!("component A\n  view\n    text \"x\" user-select=\"{v}\"\n"),
        _ => format!("component A\n  action go\n  view\n    button \"Go\" press=go buttonStyle=\"{v}\"\n"),
    }
    };
    for (attr, refused) in [
        (
            "wrap-flow",
            &["start", "end", "minimum", "maximum", "clear"][..],
        ),
        ("user-select", &["contain"]),
    ] {
        let one: Value = serde_json::from_str(&stdout(&vocab(&["--json", attr]))).unwrap();
        let row = &one["attribute"]["rows"][0];
        assert_eq!(row["refused"], serde_json::json!(refused), "{one}");
        let text = stdout(&vocab(&[attr]));
        assert!(
            text.contains(&format!("; refused: {}", refused.join("|"))),
            "{text}"
        );
        for v in row["values"].as_array().unwrap() {
            let v = v.as_str().unwrap();
            assert!(!refused.contains(&v), "{one}");
            contract::compile(&at(attr, v)).unwrap_or_else(|e| panic!("{attr}={v}: {e}"));
        }
        for v in refused {
            let error = contract::compile(&at(attr, v)).unwrap_err();
            assert!(error.message.contains("Write one of auto, "), "{error}");
        }
    }
    let one: Value = serde_json::from_str(&stdout(&vocab(&["--json", "buttonStyle"]))).unwrap();
    let names = one["attribute"]["values"].as_array().unwrap();
    assert_eq!(names.len(), 12, "{one}");
    for v in names {
        let v = v.as_str().unwrap();
        contract::compile(&at("buttonStyle", v)).unwrap_or_else(|e| panic!("{v}: {e}"));
    }
}

#[test]
fn diagnostics_and_recipes_name_no_retired_exact_mjs_tooling() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../reference/docs");
    for entry in std::fs::read_dir(format!("{root}/recipes")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|s| s.to_str()) != Some("md") {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        for forbidden in ["exact.mjs", "agent ios", "agent web", "agent macos"] {
            assert!(
                !text.contains(forbidden),
                "{} still references `{forbidden}`",
                path.display()
            );
        }
    }
    let notif = contract::compile(
        "component App:\n  action ping:\n    showNotification(title=\"Hi\")\n  view:\n    button press=ping:\n      text \"Ping\"\n",
    )
    .unwrap_err();
    assert_eq!(notif.id, "type-unknown-command");
    assert!(
        !notif.message.contains("exact.mjs") && notif.message.contains("scheduleLocal"),
        "{notif}"
    );
}

#[test]
fn push_lookup_names_registration_and_delivery() {
    for name in [
        "subscribePush",
        "unsubscribePush",
        "pushEvents",
        "pushmessage",
        "PushMessage",
    ] {
        let answer = stdout(&vocab(&[name]));
        for word in [
            "notifications.push",
            "web.vapidPublicKey",
            "pushEvents",
            "remote-notification",
            "pushmessage",
            "PushMessage",
            "e.action",
            "e.data",
            "notification_actions",
            "APNs",
        ] {
            assert!(answer.contains(word), "{answer}");
        }
    }
}

#[test]
fn viewport_lookup_points_to_segments_and_current_syntax() {
    let answer = stdout(&vocab(&["exactViewport"]));
    assert!(answer.contains("horizontalViewportSegments"));
    assert!(answer.contains("safe-area-inset-"));
    assert!(answer.contains("component Reply:"));
}

#[test]
fn a_part_of_a_file_plays_without_controls() {
    let player = |line: &str| {
        contract::compile(&format!(
            "component App:\n  state t = 2.5\n  view:\n    column:\n      {line}\n"
        ))
    };
    for line in [
        "audio \"clip.mp3\" startTime=t endTime=5",
        "video \"clip.mp4\" startTime=2.5 endTime=5",
        "video \"clip.mp4\" startTime=t endTime=1 controls=false",
        "video \"clip.mp4\" endTime=t",
        "video \"clip.mp4\" startTime=2.5",
    ] {
        assert!(player(line).is_ok(), "{line}");
    }
    for (line, id, words) in [
        (
            "text \"clip\" endTime=1",
            "lower-attr-tag",
            "`endTime` belongs to `video`",
        ),
        (
            "video \"clip.mp4\" startTime=5 endTime=5",
            "lower-attr-value",
            "`endTime` is a time after `startTime`",
        ),
        (
            "video \"clip.mp4\" endTime=0",
            "lower-attr-value",
            "`endTime` is a time after `startTime`",
        ),
        (
            "video \"clip.mp4\" startTime=-1",
            "lower-attr-value",
            "startTime",
        ),
        (
            "video \"clip.mp4\" endTime=2 controls=true",
            "lower-attr-value",
            "takes no `controls`",
        ),
    ] {
        let error = player(line).unwrap_err();
        assert_eq!(error.id, id, "{line}: {error:?}");
        assert!(error.message.contains(words), "{line}: {error:?}");
    }
    for name in ["startTime", "endTime"] {
        assert!(stdout(&vocab(&[name])).contains("`video` without `controls`"));
    }
}

#[test]
fn video_policy_is_checked_even_in_an_unused_player() {
    let policy = "audiovisualBackgroundPlaybackPolicy";
    for (tag, value, id) in [
        ("video", "always", "lower-attr-value"),
        ("audio", "pauses", "lower-attr-tag"),
    ] {
        let src = format!("component App:\n  view:\n    text \"Home\"\ncomponent Player:\n  view:\n    {tag} \"clip.mp4\" {policy}=\"{value}\"\n");
        assert_eq!(contract::compile(&src).unwrap_err().id, id);
    }
    let help = stdout(&vocab(&[policy]));
    for word in ["video", "automatic", "pauses", "continuesIfPossible"] {
        assert!(help.contains(word), "{help}");
    }
}

#[test]
fn a_command_that_is_also_an_event_shows_its_call() {
    for (name, call) in [
        ("blur", "`blur()`"),
        ("focus", "`focus(id)`"),
        ("showModal", "`showModal(id)`"),
    ] {
        let out = stdout(&vocab(&[name]));
        let command = out.lines().find(|line| line.contains("host command"));
        assert!(command.is_some_and(|line| line.contains(call)), "{out}");
    }
}

/// The repository pages that `text` names, each with its anchor.
fn pages(text: &str) -> Vec<&str> {
    let part = |c: char| !(c.is_ascii_alphanumeric() || "/-_.#{}".contains(c));
    text.split(part)
        .map(|page| page.trim_end_matches('.'))
        .filter(|page| page.contains('/') && page.contains(".md"))
        // Include paths, templates and web addresses.
        .filter(|page| !page.starts_with(['.', '/']) && !page.contains('{'))
        .collect()
}

/// Why the repository has no such page, or the page no such heading.
fn missing(page: &str) -> Option<String> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let (file, anchor) = page.split_once('#').unwrap_or((page, ""));
    let Ok(text) = std::fs::read_to_string(root.join(file)) else {
        return Some(format!("{page}: no such file"));
    };
    let slug = |heading: &str| -> String {
        let kept = |c: &char| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_');
        let heading = heading.trim().to_lowercase();
        heading.chars().filter(kept).collect::<String>()
    };
    let mut fenced = false;
    let found = text.lines().any(|line| {
        fenced ^= line.trim_start().starts_with("```");
        let title = line.trim_start_matches('#');
        !fenced && title.len() < line.len() && slug(title).replace(' ', "-") == anchor
    });
    (!anchor.is_empty() && !found).then(|| format!("{page}: no such heading"))
}

#[test]
fn every_page_the_vocabulary_names_is_in_the_repository() {
    let all = |args: &[&str]| stdout(&vocab(args));
    let sources = [
        include_str!("../../../src/vocab.rs"),
        include_str!("../../../src/vocab/concepts.md"),
    ]
    .map(str::to_owned);
    // A refused name has its advice on standard error.
    let refused = String::from_utf8(vocab(&["random"]).stderr).unwrap();
    let printed = [
        all(&[]),
        all(&["--all"]),
        all(&["--json", "--all"]),
        refused,
    ];
    let mut count = 0;
    let mut broken = Vec::new();
    for text in sources.iter().chain(&printed) {
        let pages = pages(text);
        count += pages.len();
        broken.extend(pages.into_iter().filter_map(missing));
    }
    assert!(count > 20, "{count} pages");
    assert!(broken.is_empty(), "{broken:#?}");
    for seeded in [
        "docs/recipes/motion.md",
        "docs/site/pages/styles.md#icons-and-symbolz",
    ] {
        assert!(pages(seeded).into_iter().find_map(missing).is_some());
    }
    let concepts = include_str!("../../../src/vocab/concepts.md");
    let names: std::collections::BTreeSet<_> = concepts
        .split("`contract vocab ")
        .skip(1)
        .filter_map(|rest| rest.split('`').next())
        .filter(|name| *name != "<name>")
        .collect();
    let names: Vec<_> = names.into_iter().flat_map(str::split_whitespace).collect();
    let out = vocab(&names);
    assert!(out.status.success(), "{out:?}");
}

/// A recipe names the page where the docs site sends its readers, in text and in JSON.
#[test]
fn each_recipe_names_its_current_guide() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let read = |file: &str| std::fs::read_to_string(root.join(file)).unwrap();
    let redirects = read("docs/site/constants/redirects.ts");
    let navigation = read("docs/site/constants/navigation.ts");
    let quoted = |text: &str| text.split('\'').next().unwrap().to_owned();
    let sources: std::collections::BTreeMap<String, String> = navigation
        .split("        path: '")
        .skip(1)
        .filter_map(|entry| Some((quoted(entry), quoted(entry.split_once("source: '")?.1))))
        .collect();
    let current = |recipe: &str| {
        let own = format!("contract/reference/docs/recipes/{recipe}.md");
        let Some((_, to)) = redirects.split_once(&format!("\n  '/docs/recipes/{recipe}': '"))
        else {
            return own;
        };
        let to = quoted(to);
        if to.starts_with("/docs/exact2/") {
            return own;
        }
        let (path, anchor) = to.split_once('#').unwrap_or((&to, ""));
        // A section of a split guide has a path of its own below the guide's.
        let (source, section) = match sources.get(path) {
            Some(source) => (source, ""),
            None => {
                let (guide, section) = path.rsplit_once('/').unwrap();
                (&sources[guide], section)
            }
        };
        let file = source
            .strip_prefix("@main/")
            .map_or_else(|| format!("docs/{source}"), str::to_owned);
        let anchor = if anchor.is_empty() { section } else { anchor };
        if anchor.is_empty() {
            file
        } else {
            format!("{file}#{anchor}")
        }
    };
    let mut guides = 0;
    for entry in std::fs::read_dir(root.join("contract/reference/docs/recipes")).unwrap() {
        let file = entry.unwrap().file_name().into_string().unwrap();
        let Some(recipe) = file.strip_suffix(".md") else {
            continue;
        };
        let page = current(recipe);
        assert_eq!(missing(&page), None, "{recipe}");
        guides += usize::from(!page.contains("/recipes/"));
        let json: serde_json::Value =
            serde_json::from_str(&stdout(&vocab(&["--json", recipe]))).unwrap();
        assert_eq!(json["recipe"]["path"], page.as_str(), "{recipe}");
        let text = stdout(&vocab(&[recipe]));
        assert!(
            text.contains(&format!("{recipe}: the recipe `{recipe}` ({page})\n")),
            "{recipe}: {page}"
        );
        assert!(text.contains(json["recipe"]["text"].as_str().unwrap()));
    }
    assert!(guides > 20, "{guides} guides");
}

#[test]
fn focus_help_names_the_controls_that_send_events() {
    let help = stdout(&vocab(&["focusout"]));
    for detail in [
        "FocusEvent.within",
        "relatedTarget",
        "Android, Linux and Windows, only text fields",
        "iOS",
        "keyboard focus",
        "Taking keys alone sends no focus event",
        "macOS",
        "Windows refuses `focusin` and `focusout`",
    ] {
        assert!(help.contains(detail), "{help}");
    }
}
