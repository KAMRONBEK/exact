//! W1 integration and contract tests for `LLP 1246.000`:
//! - Dynamic `TextInput` `PropId::Type` (`FieldHints.secure` live reveal/conceal at same generation)
//! - Full self-framing `FieldHints` wire projection (including `apps/shop` search-input and placeholder colour)
//! - Captured `ShownInputs::post_shown` coexistence of `text`, `submit`, and gesture `native_event`
//!   across both `Session::boot` and `Session::new_in_app`
//! - `field_edit_queued`, E9 source-contract invariants, and unknown partial node rejection.

mod wire;

#[cfg(exact_native)]
use exact_android::window::AndroidApp;
use exact_android::{FixedMeasure, Session, FLAG_FIELD_BARE};
use exact_engine_api::{SafeAreaInsets, Viewport};
use std::fs;
use std::path::PathBuf;
use wire::Mirror;

fn viewport() -> Viewport {
    Viewport {
        width: 390.0,
        height: 844.0,
        font: 16.0,
    }
}

fn compile_plan(source: &str) -> Vec<u8> {
    contract::compile(source)
        .expect("compile contract")
        .encode()
}

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

#[test]
fn hybrid_jni_uses_utf16_new_string_and_get_string_region_for_all_strings() {
    let jni_src = include_str!("../src/jni.rs");
    assert!(
        !jni_src.contains("FN_NEW_STRING_UTF")
            && !jni_src.contains("FN_GET_STRING_UTF_CHARS")
            && !jni_src.contains("FN_RELEASE_STRING_UTF_CHARS")
            && !jni_src.contains("new_string_utf("),
        "android/hybrid/src/jni.rs must use UTF-16 NewString/GetStringRegion instead of NewStringUTF/GetStringUTFChars"
    );
    assert!(jni_src.contains("unsafe fn new_jstring("));
    // Round-trip 4-byte supplementary scalars (emoji, math, CJK Ext B) and embedded NUL through UTF-16.
    for sample in [
        "Hello 🚀 world",
        "Math 𝕳 and CJK 𠀀",
        "with\0nul\0bytes",
        "",
    ] {
        let units: Vec<u16> = sample.encode_utf16().collect();
        assert_eq!(
            exact_android::fields::decode_utf16_strict(&units).as_deref(),
            Some(sample)
        );
    }
}

#[test]
fn unknown_partial_node_without_geom_is_refused_by_wire_mirror() {
    // Craft a minimal incremental delta (whole = 0) with 1 node missing MASK_GEOM (mask = 0x80).
    let mut delta = Vec::new();
    delta.extend_from_slice(&2u64.to_le_bytes()); // revision
    delta.extend_from_slice(&1u32.to_le_bytes()); // generation
    delta.push(0); // whole = false
    delta.extend_from_slice(&0u32.to_le_bytes()); // roots
    delta.extend_from_slice(&0u32.to_le_bytes()); // removed
    delta.extend_from_slice(&0u32.to_le_bytes()); // renewed
    delta.extend_from_slice(&1u32.to_le_bytes()); // node count = 1
    delta.extend_from_slice(&999u32.to_le_bytes()); // unknown node id
    delta.push(1 << 7); // MASK_META_STR without MASK_GEOM

    let mut mirror = Mirror::default();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        mirror.apply(&delta);
    }));
    assert!(
        result.is_err(),
        "unknown partial node without MASK_GEOM must fail closed"
    );
}

#[test]
fn android_field_host_source_contracts_and_line_caps_hold() {
    let root = repo();
    let activity = fs::read_to_string(
        root.join("android/hybrid/app/src/main/java/exact/android/ExactActivity.kt"),
    )
    .unwrap();
    let host = fs::read_to_string(
        root.join("android/hybrid/app/src/main/java/exact/android/ExactFieldHost.kt"),
    )
    .unwrap();
    let scene =
        fs::read_to_string(root.join("android/hybrid/app/src/main/java/exact/android/Scene.kt"))
            .unwrap();
    let native_kt =
        fs::read_to_string(root.join("android/hybrid/app/src/main/java/exact/android/Native.kt"))
            .unwrap();
    let hybrid_lib = fs::read_to_string(root.join("android/hybrid/src/lib.rs")).unwrap();
    let jni_rs = fs::read_to_string(root.join("android/hybrid/src/jni.rs")).unwrap();

    assert!(
        activity.lines().count() < 1500,
        "ExactActivity.kt exceeds 1500 lines"
    );
    assert!(
        hybrid_lib.lines().count() < 1500,
        "android/hybrid/src/lib.rs exceeds 1500 lines"
    );

    // Scene.kt skips KIND_FIELD in descendantText (password accessibility privacy) and rejects unknown partial nodes.
    assert!(scene.contains("if (node.kind == KIND_FIELD || node.isEditable) return"));
    assert!(scene.contains("check(!isNew || (mask and MASK_GEOM) != 0)"));
    assert!(scene.contains("FLAG_FIELD_SUBMIT = 1 shl 16"));
    assert!(scene.contains("FLAG_FIELD_BARE = 1 shl 17"));
    assert!(scene.contains("FLAG_FIELD_READONLY = 1 shl 9"));

    // Native.kt carries UI-captured secure flag, submit, and fieldEditQueued.
    assert!(native_kt.contains("fun text(handle: Long, revision: Long, node: Int, generation: Int, value: String, secure: Boolean, nowMs: Long): Boolean"));
    assert!(native_kt.contains("fun submit(handle: Long, revision: Long, node: Int, generation: Int, nowMs: Long): Boolean"));
    assert!(native_kt.contains(
        "fun fieldEditQueued(handle: Long, revision: Long, node: Int, generation: Int): Boolean"
    ));

    // ExactFieldHost.kt implements direct InputConnection composition tracking, try/finally watch suppression,
    // FIELDREADONLY/isEnabled, single-fire Enter, and UI-thread secure capture.
    for needle in [
        "InputConnectionWrapper",
        "if (edit.isFocused)",
        "hideSoftInputFromWindow(edit.windowToken, 0)",
        "override fun finishComposingText()",
        "BaseInputConnection.getComposingSpanStart",
        "android.text.TextUtils.equals(live, binding.lastDispatchedText)",
        "binding.suppressWatch = true",
        "binding.suppressWatch = false",
        "onDispatchText(binding.id, scene.revision, target.generation, value, binding.isSecure, binding)",
        "edit.isEnabled = !disabled",
        "node.isReadonlyField",
        "EditorInfo.IME_NULL",
        "EditorInfo.IME_ACTION_UNSPECIFIED",
        "PLACEHOLDER_COLOURED_BIT",
        "resolveFieldBackground(",
        "node.isFieldBare",
    ] {
        assert!(
            host.contains(needle),
            "ExactFieldHost.kt missing `{needle}`"
        );
    }

    let watcher = host
        .split_once("override fun afterTextChanged(")
        .unwrap()
        .1
        .split_once("edit.setOnEditorActionListener")
        .unwrap()
        .0;
    assert!(!watcher.contains("toString()"));
    assert!(watcher.contains("binding.changeDraftOriginal)"));
    assert!(watcher.contains("if (edit.inImeBatchEdit) return"));
    assert!(watcher.contains("dispatchLiveTextEdit(binding)"));

    let retire = host.split_once("private fun retireExcept(").unwrap().1;
    let clear = retire
        .find(r#"setEditTextSafely(binding, "", preserveCursor = false)"#)
        .unwrap();
    let before_clear = &retire[..clear];
    assert!(before_clear.contains("edit.pendingWindowFocus = null"));
    assert!(before_clear.contains("edit.onCompositionChanged = null"));
    assert!(before_clear.contains("scene.nodes[id]?.generation == binding.generation"));
    assert!(before_clear.contains("finishChange(id, binding)"));
    assert!(before_clear.contains(r#"recordEngineText(binding, "")"#));

    // ExactActivity syncs native fields whenever live editable nodes exist so ancestor shifts / overlays update EditText.
    assert!(
        activity.contains("if (scene.editableChanged || scene.editableIds.isNotEmpty())"),
        "ExactActivity.kt must sync native fields whenever editableIds is non-empty"
    );

    // JNI uses verified NDK table indices (163 NewString, 164 GetStringLength, 220 GetStringRegion), never 172 for string region.
    assert!(jni_rs.contains("const FN_NEW_STRING: usize = 163;"));
    assert!(jni_rs.contains("const FN_GET_STRING_LENGTH: usize = 164;"));
    assert!(jni_rs.contains("const FN_GET_STRING_REGION: usize = 220;"));
    assert!(jni_rs.contains("const FN_NEW_OBJECT_ARRAY: usize = 172;"));
}

#[test]
fn alignment_preserves_the_resolved_edges_and_native_default() {
    let plan = compile_plan(
        r#"component App:
  view:
    column:
      input text-align="left" aria-label="left" testId="left"
      input text-align="right" aria-label="right" testId="right"
      input text-align="center" aria-label="center" testId="center"
      input aria-label="default" testId="default"
      input text-align="start" aria-label="start" testId="start"
      textarea text-align="center" aria-label="area-center" testId="area-center"
      textarea text-align="right" aria-label="area-right" testId="area-right"
      textarea text-align="start" aria-label="area-start" testId="area-start"
      input direction="rtl" text-align="end" aria-label="end" testId="end"
      text "Left" text-align="left" testId="text-left"
      text "Right" text-align="right" testId="text-right"
      text "Start" text-align="start" testId="text-start"
      text "Rtl" direction="rtl" testId="text-rtl"
"#,
    );
    let mut session = Session::boot(
        &plan,
        1,
        viewport(),
        SafeAreaInsets::default(),
        FixedMeasure,
    )
    .unwrap();
    let mut scene = Mirror::default();
    scene.apply(&session.take_and_acknowledge_delta().unwrap());
    for (name, align) in [
        ("default", 0),
        ("start", 0),
        ("area-center", 1),
        ("area-right", 2),
        ("area-start", 0),
        ("center", 1),
        ("right", 2),
        ("left", 3),
        ("end", 3),
        ("text-left", 3),
        ("text-right", 2),
        ("text-start", 0),
        ("text-rtl", 2),
    ] {
        assert_eq!(
            scene.nodes[&scene.by_test_id(name).unwrap()].text_align,
            align,
            "{name}"
        );
    }
}

#[cfg(all(exact_native, exact_android_canvas))]
#[test]
fn field_scroll_margins_follow_the_style_without_moving_the_field() {
    let plan = contract::compile(
        r#"component App:
  state invalid = true
  action clear:
    invalid = false
  view:
    scroll height=300:
      input type="tel" aria-label="Phone" testId="phone" scroll-margin-bottom=(invalid ? 20 : 0)
      textarea rows=1 aria-label="Comment" testId="area" padding=4 scroll-margin="-3 0 7.5 0"
      button "Clear" press=clear testId="clear"
"#,
    )
    .unwrap();
    let mut session = Session::boot(
        &plan.encode(),
        1,
        viewport(),
        SafeAreaInsets::default(),
        FixedMeasure,
    )
    .unwrap();
    let mut scene = Mirror::default();
    scene.apply(&session.take_and_acknowledge_delta().unwrap());
    let phone = scene.by_test_id("phone").unwrap();
    let area = &scene.nodes[&scene.by_test_id("area").unwrap()];
    let clear = scene.by_test_id("clear").unwrap();
    let frame = scene.nodes[&phone].frame;
    assert_eq!(scene.nodes[&phone].field_margins, [0., 20.]);
    assert_eq!(area.field_margins, [-3., 7.5]);
    assert_eq!(area.field_insets, [4.; 4]);
    assert!(session.press(scene.revision, clear, scene.nodes[&clear].generation, 1));
    let delta = scene.apply(&session.take_and_acknowledge_delta().unwrap());
    assert!(!delta.whole);
    assert_eq!(scene.nodes[&phone].frame, frame);
    assert_eq!(scene.nodes[&phone].field_margins, [0.; 2]);
    exact_core_link::emit(&plan).expect("Android product admits the same field margins");
}

#[cfg(exact_native)]
#[test]
fn field_insets_follow_layout_even_when_the_frame_stays_fixed() {
    let plan = compile_plan(
        r##"
component App:
  state stage = 0
  action advance:
    stage = stage + 1
  view:
    column:
      button "Next" press=advance testId="next"
      textarea rows=1 font-size=14 aria-label="Plain" testId="plain"
      textarea rows=1 font-size=14 padding=8 aria-label="Padded" testId="padded"
      input value="14201" aria-label="Unstyled" testId="unstyled"
      input aria-label="Zip" testId="zip" width=200 height=36 box-sizing="border-box"
        padding-left=(stage < 2 ? 40 : 0) padding-right=(stage == 0 ? 40 : 0)
      text "Ready for pickup" width=200 height=48 box-sizing="border-box" testId="label"
        border-left-style="solid" border-left-color="#123456" border-left-width=(stage < 2 ? 4 : 0)
        padding=(stage == 0 ? 8 : stage == 1 ? 2 : 0)
      textarea rows=1 font-size=14 height=36 width=200 box-sizing="border-box" aria-label="Fixed" testId="fixed"
        border-style="solid" border-color="#123456" border-width=(stage == 1 ? 1 : 0)
        padding-top=(stage == 0 ? 8 : stage == 1 ? 2 : 0)
        padding-right=(stage == 0 ? 8 : stage == 1 ? 6 : 0)
        padding-bottom=(stage == 0 ? 8 : stage == 1 ? 4 : 0)
        padding-left=(stage == 0 ? 8 : stage == 1 ? 18 : 0)
"##,
    );
    let mut session = Session::boot(
        &plan,
        1,
        viewport(),
        SafeAreaInsets::default(),
        FixedMeasure,
    )
    .unwrap();
    let mut scene = Mirror::default();
    scene.apply(&session.take_and_acknowledge_delta().unwrap());
    let plain = &scene.nodes[&scene.by_test_id("plain").unwrap()];
    let padded = &scene.nodes[&scene.by_test_id("padded").unwrap()];
    let unstyled = &scene.nodes[&scene.by_test_id("unstyled").unwrap()];
    assert_eq!(unstyled.field_insets, [0.; 4]);
    assert_eq!(plain.field_insets, [0.; 4]);
    assert_eq!(padded.field_insets, [8.; 4]);
    assert_eq!(padded.frame[3] - 16., plain.frame[3]);

    let fixed = scene.by_test_id("fixed").unwrap();
    let zip = scene.by_test_id("zip").unwrap();
    let zip_frame = scene.nodes[&zip].frame;
    let label = scene.by_test_id("label").unwrap();
    let next = scene.by_test_id("next").unwrap();
    let frame = scene.nodes[&fixed].frame;
    let label_frame = scene.nodes[&label].frame;
    assert_eq!(scene.nodes[&label].field_insets, [8., 8., 8., 12.]);
    assert_eq!(scene.nodes[&fixed].field_insets, [8.; 4]);
    assert_eq!(scene.nodes[&zip].field_insets, [0., 40., 0., 40.]);
    for (time, edges) in [(1, [3., 7., 5., 19.]), (2, [0.; 4])] {
        assert!(session.press(scene.revision, next, scene.nodes[&next].generation, time));
        let delta = scene.apply(&session.take_and_acknowledge_delta().unwrap());
        assert!(!delta.whole);
        assert_eq!(scene.nodes[&fixed].frame, frame);
        assert_eq!(scene.nodes[&fixed].field_insets, edges);
        assert_eq!(scene.nodes[&zip].frame, zip_frame);
        let left = if time == 1 { 40. } else { 0. };
        assert_eq!(scene.nodes[&zip].field_insets, [0., 0., 0., left]);
        assert_eq!(scene.nodes[&label].frame, label_frame);
        let expected = if time == 1 { [2., 2., 2., 6.] } else { [0.; 4] };
        assert_eq!(scene.nodes[&label].field_insets, expected);
    }
}

#[cfg(exact_native)]
#[test]
fn dynamic_password_type_updates_field_hints_in_place_and_preserves_generation() {
    let src = r##"
component App:
  state revealed = false
  state secret = ""
  action toggle:
    revealed = !revealed
  action typed(v: string):
    secret = v
  view:
    column width="100%" height="100%":
      button "Toggle" press=toggle testId="toggle"
      input type=(revealed ? "text" : "password")
        value=secret
        input=typed
        placeholder="Secret"
        aria-label="Secret"
        testId="pw"
"##;
    let plan = compile_plan(src);
    let mut session = Session::boot(
        &plan,
        1,
        viewport(),
        SafeAreaInsets::default(),
        FixedMeasure,
    )
    .unwrap();
    let mut mirror = Mirror::default();
    mirror.apply(&session.take_and_acknowledge_delta().expect("initial delta"));

    let pw_id = mirror.by_test_id("pw").expect("password field mounted");
    let gen0 = mirror.nodes[&pw_id].generation;
    let hints0 = mirror.nodes[&pw_id]
        .field_hints
        .expect("FieldHints present under exact_native");
    assert!(
        hints0.secure,
        "initial revealed=false must publish secure=true"
    );
    assert_eq!(hints0.keyboard, 0, "password uses text keyboard");
    assert_eq!(hints0.capitalization, 0, "password disables capitalization");
    assert_eq!(hints0.content, 11, "password defaults to current-password");
    assert!(hints0.correction_off, "password disables autocorrection");

    // Capture a masked edit with explicit UI-captured secure=true even if Reveal runs first.
    let toggle_id = mirror.by_test_id("toggle").expect("toggle button");
    let toggle_gen = mirror.nodes[&toggle_id].generation;
    assert!(session.press(mirror.revision, toggle_id, toggle_gen, 10));
    mirror.apply(
        &session
            .take_and_acknowledge_delta()
            .expect("delta after reveal"),
    );

    let pw_after = mirror.by_test_id("pw").expect("field stays mounted");
    assert_eq!(pw_after, pw_id, "Reveal preserves field node ID");
    assert_eq!(
        mirror.nodes[&pw_after].generation, gen0,
        "Reveal preserves field generation without remount"
    );
    let hints1 = mirror.nodes[&pw_after]
        .field_hints
        .expect("FieldHints after reveal");
    assert!(!hints1.secure, "revealed=true must publish secure=false");
    assert_eq!(hints1.capitalization, 1, "text defaults to sentences");

    // Toggle back to concealed password.
    assert!(session.press(mirror.revision, toggle_id, toggle_gen, 20));
    mirror.apply(
        &session
            .take_and_acknowledge_delta()
            .expect("delta after conceal"),
    );
    let hints2 = mirror.nodes[&pw_id]
        .field_hints
        .expect("FieldHints after conceal");
    assert!(hints2.secure, "concealed again must publish secure=true");

    // Passing capture-time secure=true through text_with_capture succeeds and drains cleanly.
    assert!(session.text_with_capture(mirror.revision, pw_id, gen0, "hunter2".into(), true, 30));
    assert!(!session.field_edit_queued(mirror.revision, pw_id, gen0));
    mirror.apply(
        &session
            .take_and_acknowledge_delta()
            .expect("delta after text"),
    );
    assert_eq!(mirror.nodes[&pw_id].text, "hunter2");
}

/// The host sends each edit, and one settled text when the person leaves the field.
#[cfg(exact_native)]
#[test]
fn a_field_with_both_handlers_hears_the_text_that_was_left_in_it() {
    use exact_scene::NativeEvent::ControlChange;
    let activity = include_str!("../app/src/main/java/exact/android/ExactActivity.kt");
    let constant = format!("const val NATIVE_EVENT_CHANGE = {}\n", ControlChange as u32);
    assert!(activity.contains(&constant));
    let plan = compile_plan(
        r#"component App:
  state draft = ""
  state saved = ""
  action edit(value: string):
    draft = value
  action save(value: string):
    saved = value
  view:
    column:
      input value=draft input=edit change=save aria-label="Name" testId="name"
      text `Saved ${saved}` testId="saved"
"#,
    );
    let mut session = Session::boot(
        &plan,
        1,
        viewport(),
        SafeAreaInsets::default(),
        FixedMeasure,
    )
    .unwrap();
    let mut mirror = Mirror::default();
    mirror.apply(&session.take_and_acknowledge_delta().unwrap());
    let name = mirror.by_test_id("name").unwrap();
    let generation = mirror.nodes[&name].generation;
    let shown = mirror.revision;
    assert!(session.text_with_capture(shown, name, generation, "Ada".into(), false, 1));
    mirror.apply(&session.take_and_acknowledge_delta().unwrap());
    let saved = mirror.by_test_id("saved").unwrap();
    assert_eq!(mirror.nodes[&saved].text, "Saved ");
    // The screen can still show the revision before the last edit.
    let kind = ControlChange as u32;
    assert!(session.native_event(shown, name, generation, kind, "Ada".into(), 2));
    mirror.apply(&session.take_and_acknowledge_delta().unwrap());
    assert_eq!(mirror.nodes[&saved].text, "Saved Ada");
    // A text that was hidden when the person left it says so.
    let edits = include_str!("../app/src/main/java/exact/android/FieldEdits.kt");
    assert!(edits.contains("ExactActivity.NATIVE_EVENT_CHANGE or (1 shl 8)"));
    let hidden = kind | 1 << 8;
    assert!(session.native_event(shown, name, generation, hidden, "Eve".into(), 3));
    mirror.apply(&session.take_and_acknowledge_delta().unwrap());
    assert_eq!(mirror.nodes[&saved].text, "Saved Eve");
}

/// The keyboard still marks the text of an edit that the host sends as `marked-input`.
#[cfg(all(exact_native, any(not(exact_core_product), exact_composition)))]
#[test]
fn an_input_during_a_composition_says_so() {
    use exact_core_link::plan_uses_composition;
    use exact_scene::NativeEvent::MarkedInput;
    let composition = include_str!("../app/src/main/java/exact/android/fields/Composition.kt");
    let constant = format!("const val MARKED_INPUT = {}\n", MarkedInput as u32);
    assert!(composition.contains(&constant));
    let app = |parameters: &str, value: &str| {
        let source = format!(
            r#"component App:
  state draft = ""
  action edit({parameters}):
    draft = {value}
  view:
    input value=draft input=edit aria-label="Word" testId="word"
"#
        );
        contract::compile(&source).unwrap()
    };
    // Only an app that asks links the code that tells it.
    assert!(!plan_uses_composition(&app("value: string", "value")));
    let kind = app("value: string, e: InputEvent", "e.inputType + value");
    assert!(!plan_uses_composition(&kind));
    let plan = app(
        "value: string, e: InputEvent",
        "e.isComposing ? `${value}?` : value",
    );
    assert!(plan_uses_composition(&plan));

    let insets = SafeAreaInsets::default();
    let mut session = Session::boot(&plan.encode(), 1, viewport(), insets, FixedMeasure).unwrap();
    let mut mirror = Mirror::default();
    mirror.apply(&session.take_and_acknowledge_delta().unwrap());
    let word = mirror.by_test_id("word").unwrap();
    let generation = mirror.nodes[&word].generation;
    let shown = mirror.revision;
    let marked = MarkedInput as u32;
    assert!(session.native_event(shown, word, generation, marked, "か".into(), 1));
    mirror.apply(&session.take_and_acknowledge_delta().unwrap());
    assert_eq!(mirror.nodes[&word].text, "か?");
    assert!(session.text_with_capture(shown, word, generation, "仮".into(), false, 2));
    mirror.apply(&session.take_and_acknowledge_delta().unwrap());
    assert_eq!(mirror.nodes[&word].text, "仮");
}

#[cfg(exact_native)]
#[test]
fn field_hints_omit_an_absent_limit_and_round_trip_zero() {
    use exact_scene::FieldHints;
    let mut hints = FieldHints::default();
    let plain = serde_json::to_value(hints).unwrap();
    assert!(plain.get("max_length_plus_one").is_none());
    assert_eq!(serde_json::from_value::<FieldHints>(plain).unwrap(), hints);

    hints.max_length_plus_one = 1;
    let limited = serde_json::to_value(hints).unwrap();
    assert_eq!(limited["max_length_plus_one"], 1);
    assert_eq!(
        serde_json::from_value::<FieldHints>(limited).unwrap(),
        hints
    );
}

#[cfg(exact_native)]
#[test]
fn maxlength_tracks_the_live_limit_without_truncating_the_value() {
    let plan = compile_plan(
        r#"component App:
  state limit = 4
  action reduce:
    limit = limit - 4
  view:
    column:
      input value="Assigned" maxlength=limit padding=12 aria-label="line" testId="line"
      input type="email" multiple=true maxlength=limit aria-label="People" testId="people"
      textarea maxlength=4096 padding=3 aria-label="area" testId="area"
      input type="number" maxlength=2 aria-label="number" testId="number"
      button "Reduce" press=reduce testId="reduce"
"#,
    );
    let mut session = Session::boot(
        &plan,
        1,
        viewport(),
        SafeAreaInsets::default(),
        FixedMeasure,
    )
    .unwrap();
    let mut mirror = Mirror::default();
    for (time, expected) in [Some(4), Some(0), None].into_iter().enumerate() {
        if time > 0 {
            let id = mirror.by_test_id("reduce").unwrap();
            assert!(session.press(
                mirror.revision,
                id,
                mirror.nodes[&id].generation,
                time as u64
            ));
        }
        mirror.apply(&session.take_and_acknowledge_delta().unwrap());
        let field = |name| &mirror.nodes[&mirror.by_test_id(name).unwrap()];
        assert_eq!(field("line").text, "Assigned");
        assert_eq!(field("line").max_length, expected);
        assert_eq!(field("people").max_length, expected);
        assert_eq!(field("line").field_insets, [12.; 4]);
        assert_eq!(field("area").max_length, Some(4096));
        assert_eq!(field("number").max_length, None);
    }
}

#[cfg(exact_native)]
#[test]
fn field_hints_wire_projects_traits_placeholder_colour_and_refuses_seeded_drop() {
    let src = r##"
component App
  state q = ""
  state code = ""
  action editQ(v: string)
    q = v
  action editCode(v: string)
    code = v
  view
    column width="100%" height="100%"
      input type="search" value=q input=editQ placeholder="Search products" aria-label="Search" testId="search" enterkeyhint="search" autocapitalize="none" autocomplete="off"
      input type="text" inputmode="decimal" enterkeyhint="send" autocapitalize="words" autocomplete="email" value=code input=editCode placeholder="Amount" aria-label="Amount" testId="amount"
"##;
    let plan = compile_plan(src);
    let mut session = Session::boot(
        &plan,
        1,
        viewport(),
        SafeAreaInsets::default(),
        FixedMeasure,
    )
    .unwrap();
    let mut mirror = Mirror::default();
    mirror.apply(&session.take_and_acknowledge_delta().expect("initial delta"));

    let search = mirror.by_test_id("search").expect("search field");
    let sh = mirror.nodes[&search].field_hints.expect("search hints");
    assert_eq!(mirror.nodes[&search].placeholder, "Search products");
    assert_eq!(sh.keyboard, 7, "type=search -> keyboard 7");
    assert_eq!(sh.returnkey, 4, "enterkeyhint=search -> returnkey 4");
    assert_eq!(sh.capitalization, 0, "autocapitalize=none -> 0");
    assert_eq!(sh.content, 0, "autocomplete=off -> content 0");
    assert!(sh.correction_off, "autocomplete=off -> correction_off");
    assert!(sh.spelling_off, "autocomplete=off -> spelling_off");
    assert!(!sh.secure);

    let amount = mirror.by_test_id("amount").expect("amount field");
    let ah = mirror.nodes[&amount].field_hints.expect("amount hints");
    assert_eq!(ah.keyboard, 3, "inputmode=decimal -> keyboard 3");
    assert_eq!(ah.returnkey, 5, "enterkeyhint=send -> returnkey 5");
    assert_eq!(ah.capitalization, 2, "autocapitalize=words -> 2");
    assert_eq!(ah.content, 37, "autocomplete=email -> content 37");

    // W1 seeded failure: dropping FieldHints at the encoder emits presence tag 0 and omits traits.
    let mut dropped = Vec::new();
    exact_android::fields::encode_field_hints(
        &mut dropped,
        session.snapshot(),
        search,
        false,
        true,
        #[cfg(all(exact_native, any(exact_hint_size, not(target_os = "android"))))]
        || None,
        #[cfg(all(exact_native, exact_android_slider))]
        Default::default,
        #[cfg(exact_dynamic_colours)]
        false,
        #[cfg(exact_dynamic_colours)]
        None,
    );
    assert_eq!(
        dropped,
        vec![0],
        "seeded drop must emit tag 0 with no trait words"
    );
    let mut kept = Vec::new();
    exact_android::fields::encode_field_hints(
        &mut kept,
        session.snapshot(),
        search,
        false,
        false,
        #[cfg(all(exact_native, any(exact_hint_size, not(target_os = "android"))))]
        || None,
        #[cfg(all(exact_native, exact_android_slider))]
        Default::default,
        #[cfg(exact_dynamic_colours)]
        false,
        #[cfg(exact_dynamic_colours)]
        None,
    );
    assert_eq!(
        kept.len(),
        9,
        "present FieldHints emits tag 1 + 2 u32 words"
    );
    assert_eq!(kept[0], 1);
}

#[cfg(exact_native)]
#[test]
fn captured_submit_and_gestures_coexist_on_boot_and_in_app_and_refuse_bad_targets() {
    let src = r##"
component App
  state draft = ""
  state submitted = ""
  state swiped = 0
  state locked = false
  action edit(v: string)
    draft = v
  action save
    submitted = draft
  action onSwipe
    swiped = swiped + 1
  action lock
    locked = true
  view
    column width="100%" height="100%"
      view gesture="swipe" swiperight=onSwipe testId="card" width="100%" height=60
        text `Swiped ${swiped}` testId="swiped-count"
      input value=draft input=edit submit=save disabled=locked aria-label="Item" testId="field"
      input value=draft input=edit aria-label="Plain" testId="plain-field"
      button "Lock" press=lock testId="lock-btn"
      text `Saved:${submitted}` testId="saved"
"##;
    let plan = compile_plan(src);

    // Verify on BOTH Session::boot and Session::new_in_app.
    let run_case = |mut session: Session| {
        let mut mirror = Mirror::default();
        mirror.apply(&session.take_and_acknowledge_delta().expect("initial delta"));

        let field = mirror.by_test_id("field").expect("submit field");
        let plain = mirror.by_test_id("plain-field").expect("plain field");
        let card = mirror.by_test_id("card").expect("gesture card");
        let lock_btn = mirror.by_test_id("lock-btn").expect("lock button");

        assert_ne!(
            mirror.nodes[&field].flags & (1 << 16),
            0,
            "submit field carries flag::FIELDSUBMIT"
        );
        assert_eq!(
            mirror.nodes[&plain].flags & (1 << 16),
            0,
            "plain field without submit= omits flag::FIELDSUBMIT"
        );

        let rev = mirror.revision;
        let fgen = mirror.nodes[&field].generation;
        let pgen = mirror.nodes[&plain].generation;
        let cgen = mirror.nodes[&card].generation;

        // 1. Non-submit field, ahead revision, and stale generation are refused fail-closed.
        assert!(!session.submit(rev, plain, pgen, 1));
        assert!(!session.submit(rev + 99, field, fgen, 2));
        assert!(!session.submit(rev, field, fgen.wrapping_add(1), 3));

        // 2. Typing + submitting delivers the updated draft to the submit handler.
        assert!(session.text_with_capture(rev, field, fgen, "jacket".into(), false, 4));
        assert!(!session.field_edit_queued(rev, field, fgen));
        mirror.apply(
            &session
                .take_and_acknowledge_delta()
                .expect("delta after text"),
        );

        let rev_after_text = mirror.revision;
        assert!(session.submit(rev_after_text, field, fgen, 5));
        mirror.apply(
            &session
                .take_and_acknowledge_delta()
                .expect("delta after submit"),
        );
        let saved = mirror.by_test_id("saved").expect("saved label");
        assert_eq!(mirror.nodes[&saved].text, "Saved:jacket");

        // 3. Gesture commit via native_event still succeeds in the SAME captured session (no WrongSession!).
        let rev_before_swipe = mirror.revision;
        assert!(
            session.native_event(
                rev_before_swipe,
                card,
                cgen,
                exact_scene::NativeEvent::SwipeRight as u32,
                String::new(),
                6,
            ),
            "gesture native_event must coexist with captured submit"
        );
        mirror.apply(
            &session
                .take_and_acknowledge_delta()
                .expect("delta after swipe"),
        );
        let swiped = mirror.by_test_id("swiped-count").expect("swiped count");
        assert_eq!(mirror.nodes[&swiped].text, "Swiped 1");

        // 4. Disabling the field causes submit to be refused without running `save`.
        let lgen = mirror.nodes[&lock_btn].generation;
        assert!(session.press(mirror.revision, lock_btn, lgen, 7));
        mirror.apply(
            &session
                .take_and_acknowledge_delta()
                .expect("delta after lock"),
        );
        assert!(!session.submit(mirror.revision, field, fgen, 8));
    };

    let s1 = Session::boot(
        &plan,
        1,
        viewport(),
        SafeAreaInsets::default(),
        FixedMeasure,
    )
    .unwrap();
    run_case(s1);

    let app = AndroidApp::from_bytes(&plan).unwrap();
    let s2 = Session::new_in_app(
        &app,
        2,
        true,
        false,
        "/",
        None,
        viewport(),
        SafeAreaInsets::default(),
        FixedMeasure,
        || {},
    )
    .unwrap();
    run_case(s2);
}

#[cfg(all(exact_native, exact_canvas_images, exact_dynamic_colours))]
#[test]
fn shop_search_input_projects_exact_field_hints_over_android_wire() {
    let shop_path = repo().join("apps/shop/app.contract");
    let plan = contract::compile_path(&shop_path)
        .expect("compile apps/shop")
        .encode();
    let mut session = Session::boot(
        &plan,
        1,
        viewport(),
        SafeAreaInsets::default(),
        FixedMeasure,
    )
    .unwrap();
    let mut mirror = Mirror::default();
    mirror.apply(
        &session
            .take_and_acknowledge_delta()
            .expect("shop boot delta"),
    );

    // Navigate to Search tab via the search tab control if search-input is not on Home.
    if mirror.by_test_id("search-input").is_none() {
        let search_tab = mirror
            .by_test_id("tab-search")
            .expect("shop search tab control");
        let tab_gen = mirror.nodes[&search_tab].generation;
        assert!(session.press(mirror.revision, search_tab, tab_gen, 10));
        if let Some(d) = session.take_and_acknowledge_delta() {
            mirror.apply(&d);
        }
    }
    let search_id = mirror
        .by_test_id("search-input")
        .expect("apps/shop search-input reachable");
    let hints = mirror.nodes[&search_id]
        .field_hints
        .expect("apps/shop search-input carries FieldHints");
    assert_eq!(mirror.nodes[&search_id].placeholder, "Search products");
    assert_eq!(hints.keyboard, 7, "apps/shop search-input keyboard=search");
    assert_eq!(
        hints.returnkey, 4,
        "apps/shop search-input enterkeyhint=search"
    );
    assert_eq!(
        hints.capitalization, 0,
        "apps/shop search-input autocapitalize=none"
    );
    assert!(
        hints.correction_off,
        "apps/shop search-input autocomplete=off"
    );
    assert!(
        hints.spelling_off,
        "apps/shop search-input autocomplete=off"
    );
    assert!(!hints.secure);
}

#[test]
fn bare_and_transparent_fields_keep_transparent_background_while_default_fields_keep_surface_fill()
{
    let src = r##"
component App:
  state clear = false
  action toggle:
    clear = !clear
  view:
    column width="100%" height="100%" background-color="#F8CF68":
      button "Toggle" press=toggle testId="toggle"
      input placeholder="Default" aria-label="Default" testId="plain"
      input background-color="transparent" placeholder="Trans" aria-label="Trans" testId="trans"
      input appearance="none" background-color="transparent" placeholder="BareTrans" aria-label="BareTrans" testId="bare-trans"
      input background-color="rgba(255,255,255,0)" placeholder="Rgba" aria-label="Rgba" testId="rgba"
      input background-color="rgba(255,255,255,0)" border="1px solid #cbd5e1" placeholder="RgbaBorder" aria-label="RgbaBorder" testId="rgba-border"
      input appearance="none" placeholder="None" aria-label="None" testId="none"
      input background-color="light-dark(transparent, #1e293b)" placeholder="LightDark" aria-label="LightDark" testId="light-dark"
      input background-color=(clear ? "transparent" : "#e0f2fe") placeholder="Dyn" aria-label="Dyn" testId="dyn"
      textarea placeholder="AreaDefault" aria-label="AreaDefault" testId="ta-plain"
      textarea background-color="transparent" placeholder="AreaTrans" aria-label="AreaTrans" testId="ta-trans"
"##;
    let plan = compile_plan(src);
    let mut session = Session::boot(
        &plan,
        1,
        viewport(),
        SafeAreaInsets::default(),
        FixedMeasure,
    )
    .unwrap();
    let mut mirror = Mirror::default();
    mirror.apply(&session.take_and_acknowledge_delta().expect("initial delta"));

    let id = |name: &str| {
        mirror
            .by_test_id(name)
            .unwrap_or_else(|| panic!("missing {name}"))
    };
    let plain = id("plain");
    let trans = id("trans");
    let bare_trans = id("bare-trans");
    let rgba = id("rgba");
    let rgba_border = id("rgba-border");
    let none = id("none");
    let light_dark = id("light-dark");
    let dyn_field = id("dyn");
    let ta_plain = id("ta-plain");
    let ta_trans = id("ta-trans");
    let toggle = id("toggle");

    // Default fields keep FLAG_FIELD_BARE clear and get the default surface fill.
    for fid in [plain, ta_plain] {
        let node = &mirror.nodes[&fid];
        assert_eq!(
            node.flags & FLAG_FIELD_BARE,
            0,
            "default field {fid} must not be bare"
        );
        assert_eq!(
            node.background, 0xFFF1_F5F9,
            "default field {fid} light fill"
        );
    }
    assert_ne!(
        mirror.nodes[&ta_plain].flags & exact_scene::flag::FIELDMULTILINE,
        0
    );

    // Transparent and appearance="none" fields carry FLAG_FIELD_BARE and alpha-0 fill.
    for fid in [trans, bare_trans, rgba, none, ta_trans] {
        let node = &mirror.nodes[&fid];
        assert_ne!(
            node.flags & FLAG_FIELD_BARE,
            0,
            "bare field {fid} must set FLAG_FIELD_BARE"
        );
        assert_eq!(
            node.background, 0,
            "bare field {fid} must not receive #F1F5F9 fallback"
        );
    }
    assert_ne!(
        mirror.nodes[&ta_trans].flags & exact_scene::flag::FIELDMULTILINE,
        0
    );
    assert_ne!(mirror.nodes[&rgba_border].flags & FLAG_FIELD_BARE, 0);
    assert_eq!(
        mirror.nodes[&rgba_border].background >> 24,
        0,
        "rgba(255,255,255,0) with border must stay transparent"
    );

    // light-dark(transparent, #1e293b) is transparent in light mode and #1e293b in dark mode.
    assert_ne!(mirror.nodes[&light_dark].flags & FLAG_FIELD_BARE, 0);
    assert_eq!(mirror.nodes[&light_dark].background, 0);

    // Dynamic transparent <-> solid starts solid (#e0f2fe) with FLAG_FIELD_BARE set.
    assert_ne!(mirror.nodes[&dyn_field].flags & FLAG_FIELD_BARE, 0);
    assert_eq!(mirror.nodes[&dyn_field].background, 0xFFE0_F2FE);

    // Flip dynamic field to transparent: incremental delta drops fill to 0 instead of #F1F5F9.
    let toggle_gen = mirror.nodes[&toggle].generation;
    assert!(session.press(mirror.revision, toggle, toggle_gen, 10));
    mirror.apply(
        &session
            .take_and_acknowledge_delta()
            .expect("toggle to transparent"),
    );
    assert_ne!(mirror.nodes[&dyn_field].flags & FLAG_FIELD_BARE, 0);
    assert_eq!(mirror.nodes[&dyn_field].background, 0);

    // Dark mode: default fields switch to #1e293b, light-dark switches to #1e293b,
    // while bare/transparent fields stay alpha 0.
    assert!(session.set_dark(true));
    mirror.apply(
        &session
            .take_and_acknowledge_delta()
            .expect("dark mode delta"),
    );
    for fid in [plain, ta_plain] {
        assert_eq!(
            mirror.nodes[&fid].background, 0xFF1E_293B,
            "default field {fid} dark fill"
        );
    }
    for fid in [trans, bare_trans, rgba, none, ta_trans, dyn_field] {
        assert_eq!(
            mirror.nodes[&fid].background, 0,
            "bare field {fid} stays transparent in dark"
        );
    }
    assert_eq!(mirror.nodes[&rgba_border].background >> 24, 0);
    assert_eq!(mirror.nodes[&light_dark].background, 0xFF1E_293B);

    // Back to light mode and flip dynamic field back to solid #e0f2fe.
    assert!(session.set_dark(false));
    mirror.apply(
        &session
            .take_and_acknowledge_delta()
            .expect("light mode delta"),
    );
    assert_eq!(mirror.nodes[&light_dark].background, 0);
    let toggle_gen = mirror.nodes[&toggle].generation;
    assert!(session.press(mirror.revision, toggle, toggle_gen, 20));
    mirror.apply(
        &session
            .take_and_acknowledge_delta()
            .expect("toggle back to solid"),
    );
    assert_eq!(mirror.nodes[&dyn_field].background, 0xFFE0_F2FE);
}

#[cfg(all(debug_assertions, not(any(exact_core_product, exact_caret_color))))]
#[test]
fn a_host_without_the_caret_reader_refuses_the_plan() {
    let plan = contract::compile(
        "component App\n  view\n    input aria-label=\"Name\" caret-color=\"#123456\"\n",
    )
    .unwrap();
    let error = Session::boot(
        &plan.encode(),
        1,
        viewport(),
        SafeAreaInsets::default(),
        FixedMeasure,
    )
    .err()
    .unwrap();
    assert!(error.contains("exact_caret_color"), "{error}");
}

#[cfg(all(exact_native, exact_android_canvas, exact_caret_color))]
#[test]
fn caret_colour_follows_the_nearest_scope_and_the_fields_scheme() {
    let plan = contract::compile(
        r##"component App:
  state ink = "light-dark(#123456, #abcdef)"
  action toggle:
    ink = ink == "auto" ? "light-dark(#123456, #abcdef)" : "auto"
  view:
    column caret-color=ink:
      input aria-label="Name" testId="name"
      textarea aria-label="Body" testId="body" color-scheme="dark" padding=4 scroll-margin-bottom=12
      input aria-label="Hidden" testId="hidden" caret-color="transparent"
      textarea aria-label="Default" testId="default" caret-color="auto"
      button "Toggle" press=toggle testId="toggle"
"##,
    )
    .unwrap();
    exact_core_link::emit(&plan).expect("Android product links");
    let mut session = Session::boot(
        &plan.encode(),
        1,
        viewport(),
        SafeAreaInsets::default(),
        FixedMeasure,
    )
    .unwrap();
    let mut scene = Mirror::default();
    scene.apply(&session.take_and_acknowledge_delta().unwrap());
    let [name, body, hidden, default, toggle] =
        ["name", "body", "hidden", "default", "toggle"].map(|id| scene.by_test_id(id).unwrap());
    let light = Some(0xff12_3456);
    let dark = Some(0xffab_cdef);
    assert_eq!(scene.nodes[&name].caret_color, light);
    assert_eq!(scene.nodes[&body].caret_color, dark);
    assert_eq!(scene.nodes[&body].field_margins, [0., 12.]);
    assert_eq!(scene.nodes[&body].field_insets, [4.; 4]);
    assert_eq!(scene.nodes[&hidden].caret_color, Some(0));
    assert_eq!(scene.nodes[&default].caret_color, None);
    assert!(session.set_dark(true));
    scene.apply(&session.take_and_acknowledge_delta().unwrap());
    assert_eq!(scene.nodes[&name].caret_color, dark);
    for (time, color) in [(1, None), (2, dark)] {
        assert!(session.press(
            scene.revision,
            toggle,
            scene.nodes[&toggle].generation,
            time
        ));
        let delta = scene.apply(&session.take_and_acknowledge_delta().unwrap());
        assert!(!delta.whole);
        for id in [name, body] {
            assert_eq!(scene.nodes[&id].caret_color, color);
            assert_eq!(delta.masks[&id], 1 << 7);
        }
        for id in [hidden, default] {
            assert!(!delta.masks.contains_key(&id));
        }
    }
}

#[cfg(all(
    exact_native,
    exact_android_canvas,
    exact_caret_color,
    exact_dynamic_colours
))]
#[test]
fn an_invalid_open_colour_leaves_the_android_session_usable() {
    for row in [
        "caret-color",
        "color",
        "background-color",
        "border-top-color",
    ] {
        let source = format!(
            r##"type Palette = {{ ink: string }}
component App:
  state palette = Palette(ink="invalid-colour")
  action fix:
    palette = Palette(ink="#123456")
  action spoil:
    palette = Palette(ink="invalid-colour")
  view:
    column {row}=palette.ink border-top-width=2:
      text palette.ink testId="status"
      input aria-label="Name" testId="name"
      button "Fix" press=fix testId="fix"
      button "Spoil" press=spoil testId="spoil"
"##
        );
        let plan = contract::compile(&source).unwrap();
        assert!(
            exact_core_link::android_presenter_refusals(&plan)
                .any(|r| r.key == "host.android.initial-colour"),
            "{row}"
        );
        let mut session = Session::boot(
            &plan.encode(),
            1,
            viewport(),
            SafeAreaInsets::default(),
            FixedMeasure,
        )
        .unwrap_or_else(|err| panic!("{row}: {err}"));
        let mut scene = Mirror::default();
        scene.apply(&session.take_and_acknowledge_delta().unwrap());
        let fix = scene.by_test_id("fix").unwrap();
        assert!(session.press(scene.revision, fix, scene.nodes[&fix].generation, 10));
        scene.apply(&session.take_and_acknowledge_delta().unwrap());
        assert_eq!(
            scene.nodes[&scene.by_test_id("status").unwrap()].text,
            "#123456",
            "{row}"
        );
        // The development text reader unsets invalid ink. Paint uses the product's refusal path.
        if row != "color" {
            let spoil = scene.by_test_id("spoil").unwrap();
            assert!(
                !session.press(scene.revision, spoil, scene.nodes[&spoil].generation, 20),
                "{row}"
            );
            assert!(session.take_delta().is_none(), "{row}");
        }
        if row == "caret-color" {
            assert_eq!(
                scene.nodes[&scene.by_test_id("name").unwrap()].caret_color,
                Some(0xff123456)
            );
        }
    }
}

#[cfg(all(
    exact_native,
    exact_android_canvas,
    exact_caret_color,
    exact_dynamic_colours
))]
#[test]
fn caret_roles_follow_the_device_and_the_nearest_accent() {
    use exact_android::dynamic_colours::{MaterialRole, DYNAMIC_PALETTE_WORDS, DYNAMIC_ROLE_COUNT};
    let plan = contract::compile(
        r##"type Palette = { ink: string }
component App:
  state palette = Palette(ink="AccentColor")
  state tint = false
  action flip:
    tint = !tint
  view:
    column caret-color=palette.ink:
      input aria-label="Device" testId="device"
      column accent-color=(tint ? "#112233" : "auto"):
        textarea aria-label="Scoped" testId="scoped" color-scheme="dark"
        input aria-label="Native" testId="native" caret-color="auto"
      button "Flip" press=flip testId="flip"
"##,
    )
    .unwrap();
    let links = exact_core_link::emit_android(&plan).unwrap();
    assert!(links.contains("caret_role("));
    let mut session = Session::boot(
        &plan.encode(),
        1,
        viewport(),
        SafeAreaInsets::default(),
        FixedMeasure,
    )
    .unwrap();
    let mut scene = Mirror::default();
    let mut words = [0; DYNAMIC_PALETTE_WORDS];
    for (step, color) in [0xff22_3344u32, 0xff55_6677].into_iter().enumerate() {
        let night = color ^ 0x00ff_ffff;
        words[MaterialRole::Primary as usize] = color as i32;
        words[DYNAMIC_ROLE_COUNT + MaterialRole::Primary as usize] = night as i32;
        assert!(session.set_dynamic_palette(&words).unwrap());
        let delta = session
            .take_and_acknowledge_delta()
            .unwrap_or_else(|| panic!("palette {step}: {}", session.last_error()));
        scene.apply(&delta);
        let [device, scoped, native, flip] =
            ["device", "scoped", "native", "flip"].map(|id| scene.by_test_id(id).unwrap());
        assert_eq!(scene.nodes[&device].caret_color, Some(color));
        assert_eq!(scene.nodes[&scoped].caret_color, Some(night));
        assert_eq!(scene.nodes[&native].caret_color, None);
        for (time, tint) in [(1, 0xff11_2233), (2, night)] {
            assert!(session.press(
                scene.revision,
                flip,
                scene.nodes[&flip].generation,
                time + 2 * step as u64
            ));
            let delta = scene.apply(&session.take_and_acknowledge_delta().unwrap());
            assert!(!delta.whole);
            assert_eq!(scene.nodes[&scoped].caret_color, Some(tint));
            assert!(!delta.masks.contains_key(&device));
            assert!(!delta.masks.contains_key(&native));
        }
    }
}

#[cfg(all(exact_native, exact_scene_admission))]
#[test]
fn field_scheme_tracks_its_scope_across_window_and_local_changes() {
    let plan = compile_plan(
        r#"component App:
  state night = true
  action switchTheme:
    night = !night
  view:
    column color-scheme=(night ? "dark" : "light"):
      input type="search" aria-label="Search" testId="field"
      button "Switch" press=switchTheme testId="switch"
"#,
    );
    let mut session = Session::boot(
        &plan,
        1,
        viewport(),
        SafeAreaInsets::default(),
        FixedMeasure,
    )
    .unwrap();
    let mut scene = Mirror::default();
    scene.apply(&session.take_and_acknowledge_delta().unwrap());
    let id = scene.by_test_id("field").unwrap();
    let switch = scene.by_test_id("switch").unwrap();
    let generation = scene.nodes[&id].generation;
    assert!(scene.nodes[&id].field_dark, "dark scope in a light window");
    assert!(session.set_dark(true));
    scene.apply(&session.take_and_acknowledge_delta().unwrap());
    assert!(scene.nodes[&id].field_dark);
    for (time, dark) in [(1, false), (2, true)] {
        assert!(session.press(
            scene.revision,
            switch,
            scene.nodes[&switch].generation,
            time
        ));
        let delta = scene.apply(&session.take_and_acknowledge_delta().unwrap());
        assert!(!delta.whole);
        let field = &scene.nodes[&id];
        assert_eq!(field.field_dark, dark);
        assert_eq!(field.generation, generation);
        assert_eq!(field.field_hints.unwrap().keyboard, 7);
        assert_eq!(field.caret_color, None);
    }
}

#[cfg(all(
    exact_native,
    exact_android_canvas,
    exact_caret_color,
    exact_dynamic_colours
))]
#[test]
fn caret_ink_tracks_the_composited_accent() {
    let plan = compile_plan(
        r##"component App:
  state night = true
  action flip:
    night = !night
  view:
    column background-color=(night ? "#000" : "#fff") caret-color="AccentColorText":
      input aria-label="Name" testId="name" appearance="none" accent-color="#0001"
      button "Flip" press=flip testId="flip"
"##,
    );
    let mut session =
        Session::boot(&plan, 1, viewport(), Default::default(), FixedMeasure).unwrap();
    let mut scene = Mirror::default();
    scene.apply(&session.take_and_acknowledge_delta().unwrap());
    let field = scene.by_test_id("name").unwrap();
    let flip = scene.by_test_id("flip").unwrap();
    assert_eq!(scene.nodes[&field].caret_color, Some(0xffffffff));
    assert!(session.press(scene.revision, flip, scene.nodes[&flip].generation, 10));
    scene.apply(&session.take_and_acknowledge_delta().unwrap());
    assert_eq!(scene.nodes[&field].caret_color, Some(0xff000000));
}

#[cfg(exact_android_canvas)]
#[test]
fn android_product_recovers_invalid_text_ink_only_at_mount() {
    use exact_core_link::ANDROID_STYLES;
    use exact_core_plan::{bind_scalar_style, parse_scalar_open_with, Links, StyleUnit};
    use exact_plan::{ActionsId, Value};

    const PRODUCT: Links = Links {
        styles: Some(&StyleUnit {
            parse: parse_scalar_open_with::<true>,
            bind: Some(bind_scalar_style),
            ..*ANDROID_STYLES.styles.unwrap()
        }),
        ..ANDROID_STYLES
    };
    let plan = contract::compile(
        r#"component App:
  state ink = "bad-ink"
  action set(next: string):
    ink = next
  view:
    text "Hello" color=ink
"#,
    )
    .unwrap();
    let mut session =
        exact_core_plan::boot_selected(&plan, 1, Default::default(), "/", 0., PRODUCT).unwrap();
    assert_eq!(session.journal().len(), 1);
    assert_eq!(
        session.journal()[0],
        "view 1: invalid text-color value; unset"
    );
    session
        .action(ActionsId(0), &[Value::str("#123456")])
        .unwrap();
    assert!(session
        .action(ActionsId(0), &[Value::str("bad-ink")])
        .is_err());
    assert_eq!(
        session.reader().node_at(0).unwrap().layout.unwrap().color,
        0x123456ff
    );
    assert_eq!(session.journal().len(), 1);
}

#[cfg(exact_android_canvas)]
#[test]
fn a_field_without_a_size_follows_the_text_size_of_the_phone() {
    let plan = compile_plan(
        r#"component App:
  state name = ""
  action typed(next: string):
    name = next
  view:
    column:
      text "Name" testId="text"
      input value=name input=typed aria-label="Line" testId="line" height=48
      textarea value=name input=typed aria-label="Area" testId="area" height=96
      input value=name input=typed aria-label="Sized" testId="sized" height=48 font-size=20
"#,
    );
    let mut session =
        Session::boot(&plan, 1, viewport(), Default::default(), FixedMeasure).unwrap();
    let mut scene = Mirror::default();
    let mut sizes = |session: &mut Session| {
        scene.apply(&session.take_and_acknowledge_delta().unwrap());
        ["text", "line", "area", "sized"]
            .map(|id| scene.nodes[&scene.by_test_id(id).unwrap()].font_size)
    };
    assert_eq!(sizes(&mut session), [16., 16., 16., 20.]);
    let larger = Viewport {
        font: 28.,
        ..viewport()
    };
    assert!(session.resize(larger, SafeAreaInsets::default(), 1));
    assert_eq!(sizes(&mut session), [28., 28., 28., 20.]);
}

#[cfg(all(exact_native, any(exact_hint_size, not(target_os = "android"))))]
#[test]
fn hint_size_leaves_the_editor_and_its_frame_alone() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("app.contract");
    let source = r#"component App:
  state query = ""
  action change(value: string):
    query = value
  view:
    column:
      input value=query input=change placeholder=["Search by title or author", "Search"] aria-label="Search" font="-exact-body" testId="search":
        ::placeholder:
          font-size=SIZE
      input value=query input=change placeholder="Search" aria-label="Default" font="-exact-body" testId="plain"
"#;
    let insets = SafeAreaInsets::default();
    for size in [12, 28] {
        fs::write(&path, source.replace("SIZE", &size.to_string())).unwrap();
        let built =
            contract::compile_path_for_build(&path, Default::default(), Some("android")).unwrap();
        let (plan, _) = built.compiled.0.unwrap();
        assert!(exact_core_plan::native_tables::hint_size(&plan));
        let mut session =
            Session::boot(&plan.encode(), 1, viewport(), insets, FixedMeasure).unwrap();
        let mut scene = Mirror::default();
        let mut now = 0;
        for font in [16., 22.] {
            now += 1;
            session.resize(Viewport { font, ..viewport() }, insets, now);
            for value in ["", "x", ""] {
                while let Some(delta) = session.take_and_acknowledge_delta() {
                    scene.apply(&delta);
                }
                let id = scene.by_test_id("search").unwrap();
                if scene.nodes[&id].text != value {
                    now += 1;
                    assert!(session.text(
                        scene.revision,
                        id,
                        scene.nodes[&id].generation,
                        value.into(),
                        now
                    ));
                    while let Some(delta) = session.take_and_acknowledge_delta() {
                        scene.apply(&delta);
                    }
                }
                let field = &scene.nodes[&id];
                let plain = &scene.nodes[&scene.by_test_id("plain").unwrap()];
                assert_eq!(field.text, value);
                assert!(field.hint_choices && !plain.hint_choices);
                assert_eq!(field.placeholder, "Search by title or author\nSearch");
                assert_eq!(field.hint_size, size);
                assert_eq!(plain.hint_size, 0);
                assert_eq!(field.font_size, plain.font_size);
                #[cfg(exact_android_canvas)]
                assert_eq!(field.font_size, font);
                assert_eq!(field.frame[2..], plain.frame[2..]);
            }
        }
    }
}
