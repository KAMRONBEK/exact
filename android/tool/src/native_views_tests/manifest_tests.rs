use super::*;

#[test]
#[ignore = "requires the Android SDK and aapt2"]
fn only_picture_shares_link_the_private_png_provider() {
    if crate::link_fixture::ran_apart(
        "native_views_tests::manifest_tests::only_picture_shares_link_the_private_png_provider",
        "dev.exact.cards",
    ) {
        return;
    }
    for (arguments, pictures) in [
        (r#"text="Hi""#, false),
        (r#"text="Hi", html="<b>Hi</b>""#, false),
        (r##"files=["#card"]"##, true),
        (r#"files=cards, text="Hi", html="<b>Hi</b>""#, true),
    ] {
        let source = format!(
            r##"component App:
  state cards = ["#card"]
  action send:
    share({arguments})
  view:
    button("Share", id="card", press=send)
"##
        );
        let (dir, plan, _) = compile_app(
            r#"{"app":{"id":"dev.exact.cards","name":"Cards"}}"#,
            &source,
        );
        let out = dir.path().join("staged");
        stage_android_native_views(&plan, &dir.path().join("app"), &out).unwrap();
        let manifest = std::fs::read_to_string(out.join("AndroidManifest.xml")).unwrap();
        assert_eq!(manifest.contains("SharedPngs"), pictures, "{arguments}");
        for file in ["SharedPngs.kt", "ExactModules.json", "component-digest"] {
            assert_eq!(out.join(file).is_file(), pictures, "{arguments}: {file}");
        }
        if pictures {
            let rules = std::fs::read_to_string(out.join("activities.pro")).unwrap();
            assert!(rules.contains("-keep class exact.modules.exact_share.SharedPngs {"));
            assert!(manifest.contains(r#"android:authorities="dev.exact.cards.exact-share""#));
            assert!(manifest.contains(r#"android:exported="false""#));
            assert!(manifest.contains(r#"android:grantUriPermissions="true""#));
            assert!(!manifest.contains("EXTERNAL_STORAGE"));
        }
    }
}

#[test]
fn seeded_window_extensions_are_optional_and_only_staged_for_fold_consumers() {
    let split = r#"routes nav:
  inbox "/" split Inbox width=240 minWidth=600:
    item "/item" Item
component App:
  view:
    main:
      outlet
component Inbox:
  view:
    text "Inbox"
component Item:
  view:
    text "Item"
"#;
    let style = r#"type V = { safeAreaLeft: number }
component App:
  resource v = exactViewport() as shape V
  derive size = `calc(env(viewport-segment-width 0 0) - ${v.safeAreaLeft}px)`
  view:
    column width=size:
      text "Item"
"#;
    let check = |source: &str, needs_fold: bool| {
        let (dir, plan, _) = compile_app(
            r#"{"name":"Fold","app":{"id":"dev.exact.fold","name":"Fold"}}"#,
            source,
        );
        let out = dir.path().join("staged");
        stage_android_native_views(&plan, &dir.path().join("app"), &out).unwrap();
        if !needs_fold {
            assert!(!out.exists());
            return;
        }
        let manifest = std::fs::read_to_string(out.join("AndroidManifest.xml"))
            .expect("fold consumers need Window Extensions on the app class path");
        let (_, app) = manifest.split_once("<application").unwrap();
        let (children, _) = app.split_once("</application>").unwrap();
        assert!(children.contains(
            r#"<uses-library android:name="androidx.window.extensions" android:required="false" />"#
        ));
    };
    check(split, true);
    check(style, true);
    check(
        r#"component App:
  state size = "env(viewport-segment-height 0 0)"
  view:
    column height=size:
      text "Item"
"#,
        true,
    );
    for (field, needs_fold) in [
        ("devicePosture: string", true),
        ("horizontalViewportSegments: number", true),
        ("verticalViewportSegments: number", true),
        ("segments: Segment[]", true),
        ("width: number", false),
    ] {
        let source = format!(
            r#"type Segment = {{ x: number, y: number, width: number, height: number }}
type V = {{ {field} }}
component App:
  resource v = exactViewport() as shape V
  view:
    text "viewport-segment-width"
"#
        );
        check(&source, needs_fold);
    }
}

#[test]
fn orientation_is_staged_on_the_launch_activity_without_any_module() {
    use std::fs;
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path().join("app");
    fs::create_dir(&app).unwrap();
    let plan = contract::compile("component App:\n  view:\n    text \"Hello\"\n").unwrap();
    for (word, android) in [
        ("any", "fullUser"),
        ("portrait", "sensorPortrait"),
        ("landscape", "sensorLandscape"),
        ("portrait-primary", "portrait"),
        ("portrait-secondary", "reversePortrait"),
        ("landscape-primary", "landscape"),
        ("landscape-secondary", "reverseLandscape"),
        ("natural", "nosensor"),
    ] {
        fs::write(
            app.join("app.json"),
            serde_json::json!({"orientation":word}).to_string(),
        )
        .unwrap();
        let out = tmp.path().join(word);
        assert_eq!(stage_android_native_views(&plan, &app, &out).unwrap(), 0);
        assert_eq!(out.join("natural-orientation").exists(), word == "natural");
        let xml = fs::read_to_string(out.join("AndroidManifest.xml"))
            .expect("an orientation needs a manifest");
        let (_, activity) = xml
            .split_once("android:name=\"exact.android.ExactActivity\"")
            .unwrap();
        let (attrs, _) = activity.split_once('>').unwrap();
        assert!(!xml.contains("android:launchMode"), "{attrs}");
        assert!(
            attrs.contains(&format!("android:screenOrientation=\"{android}\"")),
            "{word}: {attrs}"
        );
    }
    fs::write(app.join("app.json"), "{}").unwrap();
    let absent = tmp.path().join("absent");
    stage_android_native_views(&plan, &app, &absent).unwrap();
    assert!(!absent.exists());
}

#[test]
fn only_an_app_that_floats_a_video_declares_the_small_window() {
    use std::fs;
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path().join("app");
    fs::create_dir(&app).unwrap();
    let staged = |name: &str, manifest: &str, source: &str| {
        fs::write(app.join("app.json"), manifest).unwrap();
        let out = tmp.path().join(name);
        stage_android_native_views(&contract::compile(source).unwrap(), &app, &out).unwrap();
        fs::read_to_string(out.join("AndroidManifest.xml")).ok()
    };
    let plain = "component App:\n  view:\n    video \"film.mp4\" controls=true\n";
    let home = "component App:\n  view:\n    video \"film.mp4\" canStartPictureInPictureAutomaticallyFromInline=true\n";
    let button = "component App:\n  action float:\n    requestPictureInPicture(\"film\")\n  view:\n    column:\n      video \"film.mp4\" id=\"film\"\n      button \"Float\" press=float\n";
    assert_eq!(staged("plain", "{}", plain), None);
    for (name, manifest, source) in [
        ("home", "{}", home),
        ("alone", "{}", button),
        ("turned", r#"{"orientation":"landscape"}"#, button),
    ] {
        let xml = staged(name, manifest, source).unwrap();
        let (_, activity) = xml
            .split_once("android:name=\"exact.android.ExactActivity\"")
            .unwrap();
        let (attrs, _) = activity.split_once('>').unwrap();
        assert!(
            attrs.contains("android:supportsPictureInPicture=\"true\""),
            "{attrs}"
        );
        assert_eq!(
            attrs.contains("sensorLandscape"),
            name == "turned",
            "{attrs}"
        );
        // Android starts an activity again for a change that it does not name.
        for change in [
            "screenSize",
            "smallestScreenSize",
            "screenLayout",
            "orientation",
        ] {
            assert!(attrs.contains(change), "{change}: {attrs}");
        }
    }
}

#[test]
fn packaged_orientation_belongs_to_the_launcher() {
    let activity = |name: &str, attr: &str| {
        format!(
        "          E: activity (line=2)\n            A: http://schemas.android.com/apk/res/android:name(0x01010003)=\"{name}\" (Raw: \"{name}\")\n{attr}"
    )
    };
    let attr = "            A: http://schemas.android.com/apk/res/android:screenOrientation(0x0101001e)=8\n";
    let launcher = "exact.android.ExactActivity";
    let app = tempfile::tempdir().unwrap();
    let check = |tree: &str, word: Option<&str>| {
        let manifest = word.map_or_else(
            || serde_json::json!({}),
            |word| serde_json::json!({"orientation": word}),
        );
        std::fs::write(app.path().join("app.json"), manifest.to_string()).unwrap();
        crate::activity::verify_orientation(tree, launcher, Some(app.path()))
    };
    let other = activity("org.example.Camera", attr);
    assert!(check(
        &format!("{other}{}", activity(launcher, attr)),
        Some("landscape-secondary")
    )
    .is_ok());
    let absent = format!("{other}{}", activity(launcher, ""));
    assert!(check(&absent, Some("landscape-secondary")).is_err());
    assert!(check(&absent, None).is_ok());
    assert!(check(&activity(launcher, attr), Some("landscape-primary")).is_err());
    assert!(check(&activity(launcher, attr), None).is_err());
}

#[test]
fn open_url_stages_only_outbound_grants_and_refuses_unwired_products() {
    use std::fs;
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path().join("app");
    fs::create_dir(&app).unwrap();
    let out = tmp.path().join("out");
    let compile = |args: &str| {
        contract::compile(&format!(
            "routes nav:\n  home \"/\":\n    item \"/item\"\n\ncomponent App:\n  derive link = searchParam(top(nav), \"url\")\n  action go:\n    openURL({args})\n  view:\n    button id=\"status\" press=go:\n      text link\n"
        )).unwrap()
    };
    let plan = compile("\"app-settings:\"");
    let stage = |plan: &exact_plan::Plan| stage_android_native_views(plan, &app, &out);
    let reply = compile("\"https://example.com\", \"status\"");
    assert!(stage(&reply).unwrap_err().contains("command.openURL.reply"));
    let manifest = app.join("app.json");
    fs::write(&manifest, r#"{"worlds":{"world":"game"}}"#).unwrap();
    assert!(stage(&plan).unwrap_err().contains("command.openURL"));
    for schemes in [
        r#""sms""#,
        r#"["sms",1]"#,
        r#"["sms","1chat"]"#,
        r#"["sms","é"]"#,
        r#"["sms","bad:"]"#,
    ] {
        let json = format!(r#"{{"open_url":{{"schemes":{schemes}}}}}"#);
        fs::write(&manifest, json).unwrap();
        let error = stage(&plan).unwrap_err();
        assert!(error.contains("open_url.schemes"), "{schemes}: {error}");
        assert!(!out.exists());
    }
    fs::write(&manifest, r#"{"open_url":{"schemes":["editor","sms"]}}"#).unwrap();
    let hello = contract::compile_path(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/hello/app.contract"),
    )
    .unwrap();
    stage(&hello).unwrap();
    assert!(!out.exists());
    let only_shares = contract::compile(
        "component App:\n  action go:\n    share(text=\"Hi\")\n  view:\n    button \"Go\" press=go\n",
    )
    .unwrap();
    stage(&only_shares).unwrap();
    let grants = fs::read_to_string(out.join("url/OpenUrlGrants.kt")).unwrap();
    // R8 drops the URL checks from an app that only shares.
    assert!(grants.contains("const val OPENS_URLS = false") && !grants.contains("sms"));
    fs::remove_dir_all(&out).unwrap();
    fs::write(
        &manifest,
        r#"{
        "open_url":{"schemes":["Editor","sms","Tool+v2.alpha-beta"]},
        "protocol_handlers":[
            {"protocol":"own+app","url":"/item?url=%s"},
            {"protocol":"archive","url":"/item?url=%s","distribution_only":true}
        ]
    }"#,
    )
    .unwrap();
    stage(&plan).unwrap();
    let grants = fs::read_to_string(out.join("url/OpenUrlGrants.kt")).unwrap();
    assert!(grants.contains("const val OPENS_URLS = true"));
    assert!(grants.contains("\"editor\"") && grants.contains("\"sms\""));
    assert!(grants.contains("\"tool+v2.alpha-beta\""));
    let xml = fs::read_to_string(out.join("AndroidManifest.xml")).unwrap();
    assert!(grants.contains("\"own+app\"") && !grants.contains("archive"));
    assert!(xml.contains("android:scheme=\"own+app\""));
    assert!(!xml.contains("editor") && !xml.contains("<queries>"));
}

/// Stages an app that runs `command` with the lines of `grants`.
fn stage_shown_file(command: &str, grants: &str) -> (tempfile::TempDir, Result<(), String>) {
    let (dir, plan, _) = compile_app(
        &format!(r#"{{"app":{{"id":"dev.exact.plans","name":"Plans"}},"grants":[{grants}]}}"#),
        &format!(
            r#"component App:
  state file = "plan"
  action go:
    {command}
    file = "map"
  view:
    button file press=go
"#
        ),
    );
    let staged =
        stage_android_native_views(&plan, &dir.path().join("app"), &dir.path().join("out"));
    (dir, staged.map(drop))
}

const SHOWN: [&str; 2] = [
    r#"showFile("app:/data/plan.pdf", title="Plan")"#,
    "showFile(`app:/data/${file}.pdf`)",
];

#[test]
#[ignore = "requires the Android SDK and aapt2"]
fn a_shown_file_stages_its_provider_and_the_granted_folders() {
    if crate::link_fixture::ran_apart(
        "native_views_tests::manifest_tests::a_shown_file_stages_its_provider_and_the_granted_folders",
        "dev.exact.plans",
    ) {
        return;
    }
    for command in SHOWN {
        let grants = r#""fs.read app:/data","fs.write app:/tmp","fs.read /data""#;
        let (dir, staged) = stage_shown_file(command, grants);
        staged.unwrap();
        let read = |file: &str| std::fs::read_to_string(dir.path().join("out").join(file));
        let grants = read("url/ShowFileGrants.kt").unwrap();
        assert!(grants.contains(r#"listOf("app:/data")"#), "{grants}");
        let manifest = read("AndroidManifest.xml").unwrap();
        for part in [
            "exact.modules.exact_share.ShownFiles",
            r#"android:authorities="dev.exact.plans.exact-show""#,
            r#"android:exported="false""#,
            r#"android:grantUriPermissions="true""#,
        ] {
            assert!(manifest.contains(part), "{part}: {manifest}");
        }
        let rules = read("activities.pro").unwrap();
        assert!(rules.contains("-keep class exact.modules.exact_share.ShownFiles {"));
        read("ShownFiles.kt").unwrap();
        read("LentFiles.kt").unwrap();
        assert!(read("SharedPngs.kt").is_err());
    }
}

/// `canShareFiles` is true only where the build finds `share-files`.
#[test]
#[ignore = "requires the Android SDK and aapt2"]
fn an_app_shares_its_files_only_with_a_folder_to_read() {
    if crate::link_fixture::ran_apart(
        "native_views_tests::manifest_tests::an_app_shares_its_files_only_with_a_folder_to_read",
        "dev.exact.plans",
    ) {
        return;
    }
    for (command, grants, shares) in [
        (
            r#"share(files=["app:/data/plan.pdf"])"#,
            r#""fs.read app:/data""#,
            true,
        ),
        (r#"share(files=["app:/data/plan.pdf"])"#, "", false),
        (
            r#"showFile("app:/data/plan.pdf")"#,
            r#""fs.read app:/data""#,
            false,
        ),
    ] {
        let (dir, staged) = stage_shown_file(command, grants);
        staged.unwrap();
        let out = dir.path().join("out");
        assert!(out.join("ShownFiles.kt").is_file());
        assert_eq!(
            out.join("share-files").is_file(),
            shares,
            "{command} {grants}"
        );
        let folders = std::fs::read_to_string(out.join("url/ShowFileGrants.kt")).unwrap();
        assert_eq!(
            folders.contains("app:/data"),
            !grants.is_empty(),
            "{folders}"
        );
    }
}

#[test]
fn a_shown_file_needs_a_grant_that_covers_its_folder() {
    let [literal, computed] = SHOWN;
    for (command, grants, says) in [
        (literal, "", r#"Add "fs.read app:/data""#),
        (computed, "", r#"Add "fs.read app:/data""#),
        (
            literal,
            r#""fs.write app:/data""#,
            r#"Add "fs.read app:/data""#,
        ),
        (
            r#"showFile("app:/cache/plan.pdf")"#,
            r#""fs.read app:/data""#,
            r#"lets `showFile` read app:/cache/plan.pdf. Add "fs.read app:/cache""#,
        ),
    ] {
        let (dir, staged) = stage_shown_file(command, grants);
        let error = staged.unwrap_err();
        assert!(error.contains(says), "{command} {grants}: {error}");
        assert!(!dir.path().join("out").exists());
    }
}

/// The folder is granted, but the running app reads no path of these forms.
#[test]
fn a_shown_file_has_a_path_that_the_app_can_read() {
    for path in [
        "app:/data",
        "app:/data//plan.pdf",
        "app:/data/../plan.pdf",
        "app:/data/floor%20plan.pdf",
        "app:/data/floor\\\\plan.pdf",
    ] {
        let (_dir, staged) =
            stage_shown_file(&format!("showFile(\"{path}\")"), r#""fs.read app:/data""#);
        let error = staged.unwrap_err();
        assert!(
            error.contains("`showFile` cannot read app:/data"),
            "{path}: {error}"
        );
    }
}

#[test]
fn a_canvas_capture_stages_the_granted_folders_or_says_what_to_change() {
    use std::fs;
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path().join("app");
    fs::create_dir(&app).unwrap();
    let out = tmp.path().join("out");
    let compile = |canvas: &str, path: &str| {
        contract::compile(&format!(
            "component App:\n  state folder = \"data\"\n  action save:\n    captureScreenshot(\"ink\", {path})\n  action saved(e: FrameCapture):\n    folder = e.path\n  view:\n    column:\n      {canvas}\n      button \"Save\" press=save\n"
        ))
        .unwrap()
    };
    let grant = |lines: &str| {
        let json =
            format!(r#"{{"app":{{"id":"com.example.ink","name":"Ink"}},"grants":[{lines}]}}"#);
        fs::write(app.join("app.json"), json).unwrap();
    };
    let ink = r#"canvas id="ink" capture=saved width=100 height=50"#;
    let tmp_file = r#""app:/tmp/a.png""#;
    let computed = "`app:/${folder}/a.png`";

    let folders =
        r#""fs.write app:/tmp","fs.read app:/data","fs.write app:/cache/ink","fs.write /data""#;
    grant(folders);
    let choice = r#"folder == "tmp" ? "app:/tmp/a.png" : "app:/data/a.png""#;
    for path in [tmp_file, computed, choice] {
        stage_android_native_views(&compile(ink, path), &app, &out).unwrap();
        let staged = fs::read_to_string(out.join("capture/CaptureGrants.kt")).unwrap();
        assert!(
            staged.contains(r#"listOf("app:/cache/ink", "app:/tmp")"#),
            "{staged}"
        );
        fs::remove_dir_all(&out).unwrap();
    }

    grant(r#""fs.write app:/""#);
    stage_android_native_views(&compile(ink, tmp_file), &app, &out).unwrap();
    let staged = fs::read_to_string(out.join("capture/CaptureGrants.kt")).unwrap();
    assert!(staged.contains(r#"listOf("app:")"#), "{staged}");
    fs::remove_dir_all(&out).unwrap();

    let drawn = r#"canvas surface=board("x") id="ink" capture=saved width=100 height=50"#;
    let bare = drawn.replace(" capture=saved", "");
    let mixed =
        "iframe \"https://example.com/\" id=\"ink\"\n      canvas id=\"other\" width=10 height=10";
    let clips = [
        "",
        ", clip=DOMRect(x=0, y=0, width=10, height=10)",
        r#", clip=DOMRect(x=0, y=0, width=frame("ink").width, height=10)"#,
    ];
    let page = r#"iframe "https://example.com/" id="ink" capture=saved"#;
    for (grants, canvas, path, says) in [
        ("", ink, tmp_file, r#"Add "fs.write app:/tmp""#),
        (r#""fs.write /data""#, ink, computed, "fs.write app:/tmp"),
        (
            r#""fs.write app:/unknown""#,
            ink,
            computed,
            "fs.write app:/tmp",
        ),
        (
            r#""fs.read app:/tmp""#,
            ink,
            computed,
            r#"Add "fs.write app:/tmp""#,
        ),
        (
            folders,
            ink,
            r#""app:/data/a.png""#,
            r#"Add "fs.write app:/data""#,
        ),
        (folders, drawn, tmp_file, "Remove `surface`"),
        (folders, page, tmp_file, "not of an `iframe`"),
        (folders, mixed, computed, "not of an `iframe`"),
        (folders, bare.as_str(), computed, "Remove `surface`"),
    ] {
        grant(grants);
        for clip in clips {
            let args = format!("{path}{clip}");
            let error =
                stage_android_native_views(&compile(canvas, &args), &app, &out).unwrap_err();
            assert!(error.contains(says), "{canvas} {args}: {error}");
            assert!(!out.exists());
        }
    }

    grant(folders);
    let spaced = compile(ink, r#""app:/data/My Pictures/a.png""#);
    let error = stage_android_native_views(&spaced, &app, &out).unwrap_err();
    let repair = r#""fs.write \"app:/data/My Pictures\"""#;
    assert!(error.contains(&format!("Add {repair} to")), "{error}");
    grant(repair);
    stage_android_native_views(&spaced, &app, &out).unwrap();
    let staged = fs::read_to_string(out.join("capture/CaptureGrants.kt")).unwrap();
    assert!(
        staged.contains(r#"listOf("app:/data/My Pictures")"#),
        "{staged}"
    );
}

const SHELF: &str = r#"routes nav:
  home "/"
  inbox "/inbox"
component App:
  view:
    main:
      text searchParam(top(nav), "link")
      text searchParam(top(nav), "title")
"#;

#[test]
#[ignore = "requires the Android SDK and aapt2"]
fn a_share_target_adds_one_entry_to_the_share_sheet() {
    if crate::link_fixture::ran_apart(
        "native_views_tests::manifest_tests::a_share_target_adds_one_entry_to_the_share_sheet",
        "dev.exact.shelf",
    ) {
        return;
    }
    let app = r#"{"app":{"id":"dev.exact.shelf","name":"Shelf"}"#;
    let share = r#""share_target":{"action":"/inbox","params":{"url":"link","title":"title"}}"#;
    let (dir, plan, _) = compile_app(&format!("{app},{share}}}"), SHELF);
    let out = dir.path().join("out");
    stage_android_native_views(&plan, &dir.path().join("app"), &out).unwrap();
    assert!(out.join("ShareTarget.kt").is_file());
    let xml = std::fs::read_to_string(out.join("AndroidManifest.xml")).unwrap();
    let manifest = roxmltree::Document::parse(&xml).unwrap();
    let words = |node: roxmltree::Node| -> Vec<String> {
        let elements = node.descendants().filter(|n| n.is_element());
        let attributes = elements.flat_map(|n| n.attributes());
        attributes
            .map(|a| format!("{}={}", a.name(), a.value()))
            .collect()
    };
    let activities = manifest.descendants();
    let activities: Vec<_> = activities.filter(|n| n.has_tag_name("activity")).collect();
    let [launcher, target] = &activities[..] else {
        panic!("{xml}");
    };
    assert!(words(*launcher).iter().all(|word| !word.contains("SEND")));
    assert_eq!(
        words(*target),
        [
            "name=exact.modules.exact_share.ShareTarget",
            "excludeFromRecents=true",
            "exported=true",
            "taskAffinity=",
            "theme=@android:style/Theme.NoDisplay",
            "name=exact.share",
            "value=/inbox?link=url;title=title",
            "name=android.intent.action.SEND",
            "name=android.intent.category.DEFAULT",
            "mimeType=text/plain",
        ]
    );
}

#[test]
fn an_app_without_a_share_target_stages_nothing_and_a_wrong_one_is_refused() {
    let app = r#"{"app":{"id":"dev.exact.shelf","name":"Shelf"}"#;
    let (dir, plan, _) = compile_app(&format!("{app}}}"), SHELF);
    let (root, out) = (dir.path().join("app"), dir.path().join("out"));
    stage_android_native_views(&plan, &root, &out).unwrap();
    assert!(!out.exists());
    let share = r#""share_target":{"action":"/inbox","params":{"text":"note"}}"#;
    std::fs::write(root.join("app.json"), format!("{app},{share}}}")).unwrap();
    for error in [
        stage_android_native_views(&plan, &root, &out).unwrap_err(),
        crate::check_manifests(&plan, &root, 29).unwrap_err(),
    ] {
        assert!(
            error.contains(r#"searchParam(top(nav), "note")"#),
            "{error}"
        );
    }
}

#[test]
fn unused_app_code_keeps_explicit_android_declarations() {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    fs::create_dir(&app).unwrap();
    fs::write(
        app.join("app.kt"),
        "val exactApp = exactExport(::App, \"unused\")",
    )
    .unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"host":{"android":{"features":[{"name":"android.hardware.nfc"}]}}}"#,
    )
    .unwrap();
    let plan = contract::compile("component App:\n  view:\n    text \"Hello\"\n").unwrap();
    let out = dir.path().join("out");
    stage_android_native_views(&plan, &app, &out).unwrap();
    let xml = fs::read_to_string(out.join("AndroidManifest.xml")).unwrap();
    assert!(xml.contains("android.hardware.nfc"), "{xml}");
}
