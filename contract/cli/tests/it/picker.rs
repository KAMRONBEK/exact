//! LLP 1069.002: `input type="file"` is a `Control` with `accept` and
//! `multiple`; `showPicker` is a host command; `change` carries a
//! `Picked[]` and `cancel` nothing; `accept` is bounded at bake.

use crate::scratch::Scratch;
use crate::source::{boxed, NoData, Source};
use exact_kernel::{Kernel, NodeType, PropId};
use exact_runner::{ControlValue, Event, Picked, Runner, Value};

const COMPOSE: &str = r#"component App
  state summary = ""
  state cancels = 0
  action choose
    showPicker("attach")
  action attach(files: Picked[])
    summary = files.map((f, i) => `${f.name}:${f.type}:${f.size}:${match f.width { case some(w) => w, case none => 0 }}`).join(",")
  action dismissed
    cancels = cancels + 1
  view
    column
      input type="file" accept="image/*, Video/MP4" multiple id="attach" testId="attach" display="none" change=attach cancel=dismissed
      input type="file" accept="image/png" id="one" testId="one" display="none"
      button press=choose testId="choose"
        text "Add"
"#;

fn boot(src: &str) -> Runner<Source> {
    Runner::boot(
        contract::compile(src).unwrap_or_else(|e| panic!("{e}")),
        boxed(NoData),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap()
}

fn view_of(r: &Runner<Source>, test_id: &str) -> u32 {
    let key = r.kernel().find_by_test_id(test_id)[0];
    r.kernel().node_by_key(key).unwrap().id
}

fn slot(r: &Runner<Source>, name: &str) -> String {
    let state = exact_runner::agent::state(r);
    let v: serde_json::Value = serde_json::from_str(&state).unwrap();
    v["slots"][name].to_string()
}

#[test]
fn a_file_input_is_a_control_with_accept_and_multiple() {
    let r = boot(COMPOSE);
    let attach = r.kernel().node(view_of(&r, "attach")).unwrap();
    assert_eq!(attach.node_type, NodeType::Control);
    assert_eq!(attach.props.str(PropId::Type), Some("file"));
    assert_eq!(attach.props.bool(PropId::Multiple), Some(true));
    let request = r.picker("attach").unwrap();
    assert_eq!(request.accept, ["image/*", "video/mp4"]);
    assert!(request.multiple);
    assert!(!r.picker("one").unwrap().multiple);
    assert!(
        r.picker("choose").is_none(),
        "only a file input is a picker"
    );
}

#[test]
fn photo_location_requires_an_explicit_image_picker_and_no_permissions() {
    let input = |attrs: &str| format!("component App\n  view\n    input type=\"file\" {attrs}\n");
    let photo = r#"accept="image/*" android.requestPhotoLocation=true"#;
    for attrs in [
        r#"accept="image/*""#,
        r#"accept="image/*" android.requestPhotoLocation=false"#,
        photo,
    ] {
        let plan = contract::compile(&input(attrs)).unwrap();
        let uses = contract::native::android_uses(&plan);
        assert_eq!(uses.contains(&"photoLocation"), attrs == photo);
        assert!(contract::native::android_permissions(&plan, Some(""), "").is_empty());
    }
    for accept in ["", "*/*", "video/*", "image/*,video/*", "image/jpeg"] {
        let source = input(&photo.replace("image/*", accept));
        let error = contract::compile(&source).unwrap_err();
        assert_eq!(error.id, "lower-picker-location");
        assert!(error.message.contains("image/*"));
    }
    let dynamic =
        input(&photo.replace("true", "ask")).replace("  view", "  state ask = true\n  view");
    assert_eq!(
        contract::compile(&dynamic).unwrap_err().id,
        "lower-picker-location"
    );
    for element in [
        "column",
        "input",
        "input type=\"checkbox\"",
        "input type=\"file\"",
    ] {
        let source =
            format!("component App\n  view\n    {element} android.requestPhotoLocation=true\n");
        assert_eq!(
            contract::compile(&source).unwrap_err().id,
            "lower-picker-location"
        );
    }
}

#[test]
fn change_carries_the_picked_records_and_cancel_nothing() {
    let mut r = boot(COMPOSE);
    let attach = view_of(&r, "attach");
    let files = Picked::payload(
        "app:/tmp/picked/1-1.jpg\tIMG_0412.HEIC\timage/jpeg\t2048\t4032\t3024\t\napp:/tmp/picked/1-2.mp4\tclip.mp4\tvideo/mp4\t9\t\t\t2.5",
    )
    .unwrap();
    r.dispatch(attach, Event::Change(ControlValue::Files(files)))
        .unwrap();
    assert_eq!(
        slot(&r, "summary"),
        "\"IMG_0412.HEIC:image/jpeg:2048:4032,clip.mp4:video/mp4:9:0\""
    );
    r.dispatch(attach, Event::Cancel).unwrap();
    assert_eq!(slot(&r, "cancels"), "1");
    // A node without `cancel=` takes it as nothing; text is refused.
    let one = view_of(&r, "one");
    r.dispatch(one, Event::Cancel).unwrap();
    assert!(r
        .dispatch(attach, Event::Change(ControlValue::Text("x".into())))
        .is_err());
}

#[test]
fn a_hold_is_answered_only_by_files_the_input_accepts() {
    let mut r = boot(COMPOSE);
    let one = r.hold_picker("one").unwrap();
    assert!(r.hold_picker("one").is_err(), "one picker at a time");
    let answer = |v: &str| exact_runner::HoldAnswer::Value(v.into());
    let e = r.answer_hold(one, &answer("/a/b.jpg")).unwrap_err();
    assert!(e.contains("not among accept"), "{e}");
    let e = r
        .answer_hold(one, &answer("/a/b.png\n/a/c.png"))
        .unwrap_err();
    assert!(e.contains("takes one file"), "{e}");
    r.answer_hold(one, &answer("/a/b.png")).unwrap();
    // Safari's rule: a HEIC photo under `image/jpeg`-only is a JPEG.
    let heic = boot(&COMPOSE.replace("accept=\"image/png\"", "accept=\"image/jpeg\""));
    let mut heic = heic;
    let t = heic.hold_picker("one").unwrap();
    heic.answer_hold(t, &answer("/a/IMG_0412.HEIC")).unwrap();
}

#[test]
fn an_unrestricted_file_input_accepts_any_file() {
    for accept in [
        "",
        "accept=\"\"",
        "accept=\"*/*\"",
        "accept=\"image/*,*/*\"",
    ] {
        let source = COMPOSE.replace("accept=\"image/png\"", accept);
        let mut r = boot(&source);
        let request = r.picker("one").unwrap();
        assert!(request.accept.is_empty() || request.accept.iter().any(|t| t == "*/*"));
        let ticket = r.hold_picker("one").unwrap();
        r.answer_hold(
            ticket,
            &exact_runner::HoldAnswer::Value("/a/archive.xyz".into()),
        )
        .unwrap();
    }
}

#[test]
fn the_bake_bounds_accept_and_refuses_capture() {
    let refused = |src: &str| contract::compile(src).unwrap_err().id;
    let view = |attrs: &str| format!("component App\n  view\n    input type=\"file\" {attrs}\n");
    assert_eq!(
        refused(&view("accept=\"application/json\"")),
        "bake-picker-accept"
    );
    assert_eq!(
        refused(&view("accept=\"application/octet-stream\"")),
        "bake-picker-accept"
    );
    assert_eq!(refused(&view("accept=\".csv\"")), "bake-picker-accept");
    for bad in [".", ".csv.", ".c sv", ".é", ".1234567890123456", ".a/b"] {
        assert_eq!(
            refused(&view(&format!("accept=\"{bad}\""))),
            "lower-picker-accept",
            "malformed picker ending {bad:?}"
        );
    }
    let bound = "component App\n  state kinds = \"image/*\"\n  view\n    input type=\"file\" accept=kinds\n";
    assert_eq!(refused(bound), "lower-picker-accept");
    assert_eq!(
        refused(&view("accept=\"image/*\" capture=\"user\"")),
        "lower-picker-capture"
    );
    // The refusal names the camera's route, as rules/DEFERRED.md now says it.
    let capture = contract::compile(&view("accept=\"image/*\" capture=\"user\""))
        .unwrap_err()
        .message;
    assert!(
        capture.contains("native module") && capture.contains("device.camera"),
        "{capture}"
    );
    assert_eq!(
        refused("component App\n  view\n    input accept=\"image/*\"\n"),
        "lower-attr-tag"
    );
    contract::compile(&view("accept=\"image/heic,video/*\"")).unwrap();
}

#[test]
fn literal_show_picker_targets_need_a_file_input_id_not_a_test_id() {
    let missing = COMPOSE.replace(" id=\"attach\"", "");
    let error = contract::compile(&missing).unwrap_err();
    assert_eq!(error.id, "bake-picker-id");
    assert!(error.message.contains("testId is a separate identifier"));
    assert!(contract::compile(COMPOSE).is_ok());
    let wrong_type = COMPOSE
        .replace("showPicker(\"attach\")", "showPicker(\"choose\")")
        .replace("button press=choose", "button id=\"choose\" press=choose");
    assert_eq!(
        contract::compile(&wrong_type).unwrap_err().id,
        "bake-picker-id"
    );
    // A dynamic id or target cannot be proved absent at compile time.
    let dynamic = COMPOSE.replace("id=\"attach\"", "id=summary");
    assert!(contract::compile(&dynamic).is_ok());
    let dynamic_target = COMPOSE.replace("showPicker(\"attach\")", "showPicker(summary)");
    assert!(contract::compile(&dynamic_target).is_ok());
}

#[test]
fn declared_audio_and_xhtml_types_compile_and_accept_agent_picks() {
    let dir = Scratch::new(format!("exact-picker-types-{}", std::process::id()));
    let result = std::panic::catch_unwind(|| {
        for (mime, name) in [
            ("audio/mpeg", "song.mp3"),
            ("audio/wav", "take.wav"),
            ("audio/mp4", "voice.m4a"),
            ("audio/ogg", "clip.ogg"),
            ("application/xhtml+xml", "page.xhtml"),
        ] {
            let manifest = serde_json::json!({
                "name": "Picker", "app": {"id": "test.picker", "name": "Picker"},
                "file_handlers": [{"action": "/", "accept": {(mime): []}}]
            });
            std::fs::write(dir.join("app.json"), manifest.to_string()).unwrap();
            std::fs::write(
                dir.join("app.contract"),
                COMPOSE.replace("accept=\"image/png\"", &format!("accept=\"{mime}\"")),
            )
            .unwrap();
            let plan = contract::compile_path(&dir.join("app.contract")).unwrap();
            let mut r = Runner::boot(
                plan,
                boxed(NoData),
                Kernel::with_monospace(),
                Default::default(),
                "/",
            )
            .unwrap();
            let ticket = r.hold_picker("one").unwrap();
            r.answer_hold(
                ticket,
                &exact_runner::HoldAnswer::Value(format!("/a/{name}")),
            )
            .unwrap();
            assert_eq!(exact_runner::picker_support::mime_for(name), mime);
        }
        std::fs::write(
            dir.join("app.contract"),
            COMPOSE.replace("image/png", "audio/*"),
        )
        .unwrap();
        assert_eq!(
            contract::compile_path(&dir.join("app.contract"))
                .unwrap_err()
                .id,
            "bake-picker-accept"
        );
    });
    std::fs::remove_dir_all(dir).unwrap();
    if let Err(error) = result {
        std::panic::resume_unwind(error);
    }
}

/// LLP 1173 D2: `startIn=` trails each picker's arguments and makes either
/// `saveFile` form five; a call without it lowers as before.
#[test]
fn start_in_trails_the_pickers_and_save_file() {
    let src = r#"component App
  state folder = "doc:/4/notes"
  action a
    showOpenFilePicker("x", startIn="pictures")
  action b
    showOpenFilePicker("x", true, startIn=folder)
  action c
    showDirectoryPicker("x", startIn="downloads")
  action d
    showSaveFilePicker("x", "a.png", startIn="screenshots")
  action e
    saveFile("x", "app:/data/a.png", "a.png", startIn="pictures")
  action f
    saveFile("x", text="t", suggestedName="a.md", startIn="documents")
  action g
    showSaveFilePicker("x", "a.png")
  action h
    saveFile("x", "app:/data/a.png", "a.png")
  action openMessage
    showOpenFilePicker("x", apple.message="Open a project")
  action directoryMessage
    showDirectoryPicker("x", apple.message=folder, startIn="downloads")
  action project
    showDirectoryPicker("x", apple.message=folder)
  action saveMessage
    showSaveFilePicker("x", "a.png", apple.message="Save a copy")
  view
    input id="x" display="none"
"#;
    let mut r = boot(src);
    let (s, none) = (Value::str, Value::Option(None));
    let cases = [
        ("a", vec![s("x"), none.clone(), s("pictures")]),
        ("b", vec![s("x"), Value::Bool(true), s("doc:/4/notes")]),
        ("c", vec![s("x"), s("downloads")]),
        ("project", vec![s("x"), none.clone(), s("doc:/4/notes")]),
        ("d", vec![s("x"), s("a.png"), s("screenshots")]),
        (
            "e",
            vec![
                s("x"),
                s("app:/data/a.png"),
                s("a.png"),
                none.clone(),
                s("pictures"),
            ],
        ),
        (
            "f",
            vec![s("x"), none.clone(), s("a.md"), s("t"), s("documents")],
        ),
        ("g", vec![s("x"), s("a.png")]),
        ("h", vec![s("x"), s("app:/data/a.png"), s("a.png")]),
        (
            "openMessage",
            vec![s("x"), none.clone(), none.clone(), s("Open a project")],
        ),
        (
            "directoryMessage",
            vec![s("x"), s("downloads"), s("doc:/4/notes")],
        ),
        (
            "saveMessage",
            vec![s("x"), s("a.png"), none.clone(), s("Save a copy")],
        ),
    ];
    for (action, args) in cases {
        r.act(action, vec![]).unwrap();
        let commands = r.take_commands();
        assert_eq!(commands.len(), 1, "{action}");
        if let Some(kind) = exact_runner::file_pickers::Kind::of(&commands[0].name) {
            // The painted hosts read this tuple directly, including its absent startIn slot.
            exact_runner::file_pickers::Picker::from_args(kind, &commands[0].args).unwrap();
        }
        let got: Vec<_> = (commands[0].args.iter())
            .map(|v| match v {
                Value::Option(Some(v)) => (**v).clone(),
                v => v.clone(),
            })
            .collect();
        assert_eq!(got, args, "{action}");
    }
}

#[test]
fn document_picker_option_errors_name_the_argument() {
    for (args, reason) in [
        ("apple.message=1", "`apple.message=` is a string"),
        (
            r#"apple.message="a", apple.message="b""#,
            "`apple.message=` is given twice",
        ),
        (r#"message="a""#, "does not take `message=`"),
        (r#"prompt="a""#, "does not take `prompt=`"),
        (r#"apple.prompt="a""#, "does not take `apple.prompt=`"),
    ] {
        let src = format!("component App\n  action pick\n    showDirectoryPicker(\"x\", {args})\n  view\n    input id=\"x\"\n");
        let e = contract::compile(&src).unwrap_err();
        assert_eq!(e.id, "type-file-picker-argument");
        assert!(e.message.contains(reason), "{}", e.message);
        if reason.starts_with("does not take") {
            assert!(e.message.contains("`startIn=` and `apple.message=`"));
        }
    }
}
