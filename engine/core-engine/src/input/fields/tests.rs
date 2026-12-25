use super::*;
#[cfg(exact_native)]
use exact_core_plan::{CARRIED, PROPERTY_WORDS};

pub(crate) struct Fields {
    pub engine: CoreEngine,
    revision: u64,
    #[cfg(exact_native)]
    generation: u32,
}

impl Fields {
    pub fn open(source: &str) -> Self {
        #[cfg(exact_engine_development)]
        let mut engine = {
            let dir = tempfile::tempdir().unwrap();
            let entry = dir.path().join("app.contract");
            std::fs::write(&entry, source).unwrap();
            CoreEngine::compiled(&Compiled::new(&entry).unwrap(), 7).unwrap()
        };
        #[cfg(not(exact_engine_development))]
        let mut engine = {
            let host = crate::failure_tests::test_host(Viewport {
                width: 320.,
                height: 640.,
                font: 16.,
            });
            CoreEngine::new(&contract::compile(source).unwrap(), 7, host).unwrap()
        };
        #[cfg(exact_native)]
        {
            engine.install_field_policy();
            engine.install_field_submit();
        }
        engine.set_captured_mode(true, true);
        engine.open("/").unwrap();
        let mut fields = Self {
            engine,
            revision: 0,
            #[cfg(exact_native)]
            generation: 0,
        };
        fields.present();
        fields
    }

    fn node(&mut self, id: &str) -> u32 {
        match self.engine.sync(Question::Find { test_id: id.into() }) {
            Ok(Answered::Node(Some(node))) => node,
            other => panic!("{id}: {other:?}"),
        }
    }

    fn state(&self, name: &str) -> &str {
        self.engine.slot_by_name(name).unwrap().as_str().unwrap()
    }

    #[cfg(exact_engine_development)]
    fn type_text(&mut self, text: &str) {
        let node = self.node("field");
        let event = Event::Text {
            node,
            text: text.into(),
        };
        assert_eq!(self.engine.post(event), Verdict::Queued);
        assert_eq!(self.engine.run(), Verdict::Accepted);
    }

    pub fn present(&mut self) {
        while let Some(revision) = self.engine.take_revision().unwrap() {
            let h = revision.header;
            let shown = Acknowledgement::new(h.session, h.revision, h.generation);
            assert_eq!(self.engine.acknowledge(shown), Verdict::Accepted);
            self.revision = h.revision;
            #[cfg(exact_native)]
            {
                self.generation = h.generation;
            }
        }
    }

    pub fn press(&mut self, id: &str) {
        let node = self.node(id);
        assert_eq!(self.engine.post(Event::Press { node }), Verdict::Queued);
        assert_eq!(self.engine.run(), Verdict::Accepted);
    }

    /// Post an input for the presented revision and run it.
    fn shown(&mut self, id: &str, input: impl FnOnce(Target) -> ShownInput) -> Verdict {
        let node = self.node(id);
        let generation = self.engine.node_generation(node).unwrap();
        let input = input(Target::new(self.revision, node, generation));
        let identity = self.engine.shown_identity();
        let posted = self
            .engine
            .post_shown(identity, self.revision, generation, input);
        assert_eq!(posted, Verdict::Queued);
        self.engine.run()
    }

    #[cfg(exact_native)]
    pub fn edit(&mut self, id: &str, text: &str) -> Verdict {
        self.shown(id, |t| ShownInput::text(t.node, text.into(), false))
    }

    /// The text that a person leaves in a field with an `input` and a `change` handler.
    #[cfg(exact_native)]
    fn settle(&mut self, id: &str, text: &str, hidden: bool) -> Verdict {
        self.shown(id, |target| {
            ShownInput::from(Event::Native {
                target,
                kind: exact_scene::NativeEvent::ControlChange,
                request: u64::from(hidden),
                value: text.into(),
            })
        })
    }
}

#[cfg(exact_native)]
pub(crate) const SIGN_IN: &str = r#"type Login = { user: string, password: string }

component App:
  state draft = ""
  state login = Login(user="reader", password="stored secret")
  state sent = ""
  state form = Login(user="", password="")
  state revealed = false
  state mounted = true
  action edit(value: string):
    draft = value
  action editLogin(value: string):
    login = Login(user=login.user, password=value)
  action send:
    sent = draft
    form = Login(user="reader", password=draft)
    draft = ""
  action sendLogin:
    sent = login.password
  action replace:
    draft = "next secret"
  action wipe:
    sent = "public"
  action reveal:
    revealed = !revealed
  action mount:
    mounted = !mounted
  task late mount:
    after(10, send)
  view:
    column:
      if mounted:
        input type=(revealed ? "text" : "password") value=draft input=edit submit=send blur=send aria-label="Password" testId="field"
      input type="password" value=login.password input=editLogin aria-label="Login" testId="login"
      button "Send" press=send testId="send"
      button "Send login" press=sendLogin testId="send-login"
      button "Replace" press=replace testId="replace"
      button "Wipe" press=wipe testId="wipe"
      button "Reveal" press=reveal testId="reveal"
      button "Mount" press=mount testId="mount"
"#;

/// The login field starts with a password. Afterwards a text can leave its field
/// through Return, a button or a timer, or an action overwrites it.
#[cfg(exact_native)]
#[test]
fn a_password_stays_out_of_every_recorded_turn() {
    let blur = |target| {
        ShownInput::from(Event::Native {
            target,
            kind: exact_scene::NativeEvent::Blur,
            request: 0,
            value: String::new(),
        })
    };
    let cases: [(&str, &str, &dyn Fn(&mut Fields)); 7] = [
        ("return", "field", &|f| {
            let sent = f.shown("field", |target| Event::Submit { target }.into());
            assert_eq!(sent, Verdict::Accepted);
        }),
        ("blur", "field", &|f| {
            assert_eq!(f.shown("field", blur), Verdict::Accepted)
        }),
        ("button", "field", &|f| f.press("send")),
        ("timer", "field", &|f| {
            f.engine.post(Event::Clock { by_ms: Some(10.) });
            assert_eq!(f.engine.run(), Verdict::Accepted);
        }),
        ("record", "login", &|f| f.press("send-login")),
        ("unmounted", "field", &|f| {
            f.press("mount");
            f.present();
            f.press("send");
        }),
        ("overwritten", "field", &|f| f.press("replace")),
    ];
    let mut shown = Vec::new();
    for (name, field, step) in cases {
        let mut fields = Fields::open(SIGN_IN);
        assert_eq!(fields.edit(field, "sample secret"), Verdict::Accepted);
        fields.present();
        step(&mut fields);
        let sent = [fields.state("sent"), fields.state("draft")];
        assert!(sent.concat().contains("secret"), "{name}: {sent:?}");
        let engine = &fields.engine;
        for turn in engine.turns(0) {
            #[cfg(not(exact_engine_development))]
            let old = ();
            #[cfg(exact_engine_development)]
            let old = engine.detail(turn.index).map(|detail| &detail.old);
            let record = format!("{name}: {turn:?} {old:?}");
            if record.contains("secret") {
                shown.push(record);
            }
        }
        // Text that no password field shows stays readable.
        fields.press("wipe");
        let turn = fields.engine.turns(0).pop().unwrap();
        assert_eq!(turn.writes[0].value, "\"public\"", "{name}");
    }
    assert!(shown.is_empty(), "{shown:#?}");
}

/// The Mac reports the lost focus of a removed field while it records the turn.
#[cfg(exact_mac_focus)]
#[test]
fn a_password_moved_by_a_removed_fields_focus_stays_out_of_the_record() {
    let mut fields = Fields::open(
        r#"component App:
  state draft = "stored secret"
  state sent = ""
  state mounted = true
  action edit(value: string):
    draft = value
  action close:
    draft = "next secret"
    mounted = false
  action leave:
    sent = draft
    draft = ""
  view:
    column focusout=leave:
      if mounted:
        input type="password" value=draft input=edit aria-label="Password" testId="field"
      button "Close" press=close testId="close"
"#,
    );
    let focused = fields.shown("field", |target| {
        ShownInput::from(Event::Native {
            target,
            kind: exact_scene::NativeEvent::Focus,
            request: 0,
            value: String::new(),
        })
    });
    assert_eq!(focused, Verdict::Accepted);
    fields.press("close");
    assert_eq!(fields.state("sent"), "next secret");
    let record = format!("{:?}", fields.engine.turns(0));
    assert!(!record.contains("secret"), "{record}");
}

#[cfg(exact_native)]
#[test]
fn a_password_that_looks_like_punctuation_leaves_the_record_whole() {
    for password in [",", "\"", "\\"] {
        let mut fields = Fields::open(SIGN_IN);
        assert_eq!(fields.edit("field", password), Verdict::Accepted);
        fields.present();
        fields.press("send");
        let turn = fields.engine.turns(0).pop().unwrap();
        let form = turn.writes.iter().find(|w| w.slot == "form").unwrap();
        assert_eq!(form.value, "[\"reader\",\"•••\"]", "{password}");
    }
}

#[cfg(exact_native)]
#[test]
fn a_settled_password_reaches_its_reader_and_stays_out_of_the_record() {
    let mut fields = Fields::open(
        r#"component App:
  state draft = ""
  state saved = ""
  action edit(value: string):
    draft = value
  action save(value: string):
    saved = value
  view:
    input type="password" value=draft input=edit change=save aria-label="Password" testId="field"
"#,
    );
    assert_eq!(fields.edit("field", "sample secret"), Verdict::Accepted);
    fields.present();
    assert_eq!(
        fields.settle("field", "sample secret", false),
        Verdict::Accepted
    );
    assert_eq!(fields.state("saved"), "sample secret");
    let record = format!("{:?}", fields.engine.turns(0));
    assert!(!record.contains("secret"), "{record}");
}

/// A person can leave a password just before the app reveals the field.
#[cfg(exact_native)]
#[test]
fn a_password_that_was_hidden_when_it_was_left_stays_out_of_the_record() {
    let mut fields = Fields::open(
        r#"component App:
  state revealed = false
  state saved = ""
  action save(value: string):
    saved = value
  action reveal:
    revealed = true
  view:
    column:
      input type=(revealed ? "text" : "password") change=save aria-label="Password" testId="field"
      button "Reveal" press=reveal testId="reveal"
"#,
    );
    fields.press("reveal");
    fields.present();
    assert_eq!(
        fields.settle("field", "sample secret", true),
        Verdict::Accepted
    );
    assert_eq!(fields.state("saved"), "sample secret");
    let record = format!("{:?}", fields.engine.turns(0));
    assert!(!record.contains("secret"), "{record}");
}

/// The app shows the text on screen, so the record of it is ordinary too.
#[cfg(exact_native)]
#[test]
fn text_of_a_revealed_password_field_stays_readable() {
    let mut fields = Fields::open(SIGN_IN);
    fields.press("reveal");
    fields.present();
    assert_eq!(fields.edit("field", "plain text"), Verdict::Accepted);
    fields.present();
    fields.press("send");
    let turn = fields.engine.turns(0).pop().unwrap();
    let sent = turn.writes.iter().find(|w| w.slot == "sent").unwrap();
    assert_eq!(sent.value, "\"plain text\"");
}

/// Hosts send the settled text of a field with both handlers when it loses focus.
#[test]
fn a_settled_value_for_a_field_that_became_read_only_changes_nothing() {
    let mut fields = Fields::open(&LOCKED.replace("input=write", "input=write change=write"));
    let node = fields.node("note");
    fields.engine.terminal_change(node, "written").unwrap();
    fields.present();
    fields.press("lock");
    fields.engine.terminal_change(node, "late").unwrap();
    #[cfg(not(exact_native))]
    {
        let action = exact_engine_api::FieldAction::Change("late".into());
        let late = fields.shown("note", |_| Event::Field { node, action }.into());
        assert_eq!(late, Verdict::Dropped);
    }
    assert_eq!(fields.state("note"), "written");
}

const LOCKED: &str = r#"component App:
  state note = "kept"
  state locked = false
  action write(value: string):
    note = value
  action lock:
    locked = true
  view:
    column:
      input value=note readonly=locked input=write aria-label="Note" testId="note"
      button "Lock" press=lock testId="lock"
"#;

#[cfg(exact_native)]
#[test]
fn an_edit_for_a_field_that_became_read_only_is_dropped() {
    let mut fields = Fields::open(&LOCKED.replace("input=write", "input=write change=write"));
    assert_eq!(fields.edit("note", "written"), Verdict::Accepted);
    fields.present();
    fields.press("lock");
    // The host still shows the field unlocked.
    assert_eq!(fields.edit("note", "late"), Verdict::Dropped);
    let marked = fields.shown("note", |target| {
        ShownInput::from(Event::Native {
            target,
            kind: exact_scene::NativeEvent::MarkedInput,
            request: 0,
            value: "late".into(),
        })
    });
    assert_eq!(marked, Verdict::Dropped);
    assert_eq!(fields.settle("note", "late", false), Verdict::Dropped);
    let node = fields.node("note");
    let settled = exact_scene::Observation {
        session: 7,
        revision: fields.revision,
        generation: fields.generation,
        node,
        node_generation: fields.engine.node_generation(node).unwrap(),
        interaction: 1,
        kind: exact_scene::Observed::Value as u32,
        phase: exact_scene::Phase::Completed as u32,
        value_offset: 7,
        value_count: 4,
    };
    let settled = ShownInput::observation(settled, b"writtenlate".to_vec(), false);
    let engine = &mut fields.engine;
    assert_eq!(engine.post_observation(settled), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Dropped);
    assert_eq!(fields.state("note"), "written");
}

#[cfg(exact_native)]
fn found<const SELECT: u32>(field: &str) -> bool {
    let source = format!(
        r#"component App:
  state draft = ""
  state open = false
  action edit(value: string):
    draft = value
  view:
    {field} value=draft input=edit aria-label="Field"
"#
    );
    let plan = contract::compile(&source).unwrap();
    assert!(exact_core_plan::needs_property_words(&plan));
    super::declared::<SELECT>(&plan).is_some()
}

/// A release product selects the bits that its plan needs. One with a fixed
/// password field needs no carried column.
#[cfg(exact_native)]
#[test]
fn a_product_with_only_a_fixed_password_field_finds_it() {
    assert!(found::<PROPERTY_WORDS>(r#"input type="password""#));
}

#[cfg(exact_native)]
#[test]
fn fields_that_can_never_hide_their_text_are_no_password_fields() {
    for field in [
        r#"input type="search""#,
        r#"input type=(open ? "search" : "text")"#,
        r#"textarea type="password""#,
        r#"input type=(draft == "password" ? "search" : "text")"#,
    ] {
        assert!(!found::<CARRIED>(field), "{field}");
    }
    let toggled = r#"input type=(open ? "text" : "password")"#;
    assert!(found::<CARRIED>(toggled));
}

#[cfg(exact_engine_development)]
#[test]
fn screen_and_target_mask_the_same_password() {
    let mut fields = Fields::open(
        r#"component App:
  state draft = "sample secret"
  state revealed = false
  action reveal:
    revealed = true
  view:
    column:
      input type=(revealed ? "text" : "password") value=draft aria-label="Password" testId="field"
      button "Reveal" press=reveal testId="reveal"
"#,
    );
    let check = |fields: &mut Fields, expected: &str| {
        let node = fields.node("field");
        let read = fields.engine.sync(Question::Text { node }).unwrap();
        assert_eq!(read, Answered::Texts(vec![expected.into()]));
        assert_eq!(fields.engine.screen().unwrap(), [expected, "Reveal"]);
        let scene = fields.engine.walk().unwrap().unwrap();
        assert_eq!(scene.sides.texts[&u64::from(node)].1, expected);
    };
    check(&mut fields, "•••");
    fields.press("reveal");
    fields.present();
    check(&mut fields, "sample secret");
}

#[cfg(any(exact_native, exact_engine_development))]
#[test]
fn a_password_hidden_between_turns_stays_out_of_the_timer_record() {
    let mut fields = Fields::open(
        r#"component App:
  state draft = "sample secret"
  state revealed = true
  state sent = ""
  action changed(e: KeyboardGeometryEvent):
    revealed = e.height > 0
  action send:
    sent = draft
    draft = ""
  task late mount:
    after(10, send)
  view:
    main keyboardgeometrychange=changed:
      input type=(revealed ? "text" : "password") value=draft aria-label="Password"
"#,
    );
    let engine = &mut fields.engine;
    for height in [200., 0.] {
        let mut sample = engine.viewport_sample();
        sample.keyboard_height = height;
        engine.resize_placed(sample, height);
        assert_eq!(engine.keyboard_settled(height), Verdict::Accepted);
    }
    engine.post(Event::Clock { by_ms: Some(10.) });
    assert_eq!(engine.run(), Verdict::Accepted);
    assert_eq!(fields.state("sent"), "sample secret");
    let turn = fields.engine.latest_turn().unwrap();
    let sent = turn.writes.iter().find(|w| w.slot == "sent").unwrap();
    assert_eq!(sent.value, "\"•••\"", "{turn:?}");
    assert!(!format!("{turn:?}").contains("secret"));
    #[cfg(exact_engine_development)]
    assert!(!format!("{:?}", fields.engine.detail(turn.index)).contains("secret"));
}

#[cfg(exact_native)]
#[test]
fn a_password_trimmed_and_sent_in_one_turn_stays_out_of_the_record() {
    let mut fields = Fields::open(
        r#"component App:
  state draft = " sample secret "
  state sent = ""
  action tidy:
    draft = draft.trim()
  action send:
    sent = draft
    draft = ""
  view:
    column focusout=send:
      input type="password" value=draft blur=tidy aria-label="Password" testId="field"
"#,
    );
    let blurred = fields.shown("field", |target| {
        ShownInput::from(Event::Native {
            target,
            kind: exact_scene::NativeEvent::Blur,
            request: 0,
            value: String::new(),
        })
    });
    assert_eq!(blurred, Verdict::Accepted);
    assert_eq!(fields.state("sent"), "sample secret");
    let turn = fields.engine.latest_turn().unwrap();
    let sent = turn.writes.iter().find(|w| w.slot == "sent").unwrap();
    assert_eq!(sent.value, "\"•••\"", "{turn:?}");
    assert!(!format!("{turn:?}").contains("secret"));
    #[cfg(exact_engine_development)]
    assert!(!format!("{:?}", fields.engine.detail(turn.index)).contains("secret"));
}

#[cfg(any(exact_native, exact_engine_development))]
#[test]
fn an_unmounted_email_or_text_field_keeps_its_value_readable() {
    let fields = Fields::open(
        r#"component App:
  state draft = "plain text"
  state mounted = false
  view:
    column:
      if mounted:
        input type=(draft.includes("@") ? "email" : "text") value=draft aria-label="Draft"
"#,
    );
    let turn = fields.engine.latest_turn().unwrap();
    let draft = turn.writes.iter().find(|w| w.slot == "draft").unwrap();
    assert_eq!(draft.value, "\"plain text\"");
    assert!(fields.engine.log.passwords.is_none());
}

#[cfg(exact_engine_development)]
#[test]
fn a_password_edit_preserves_other_writes_and_their_old_values() {
    let mut fields = Fields::open(
        r#"component App:
  state draft = ""
  state dirty = false
  state error = "Try again"
  state sent = ""
  state message = ""
  action edit(value: string):
    if dirty:
      sent = value
      draft = ""
    else:
      draft = value
    dirty = true
    error = ""
    message = "PIN=" + value
  view:
    input type="password" value=draft input=edit aria-label="Password" testId="field"
"#,
    );
    fields.type_text("first secret");
    let turn = fields.engine.latest_turn().unwrap();
    let old = &fields.engine.detail(turn.index).unwrap().old;
    let change = |i: usize| {
        let w = &turn.writes[i];
        (
            w.slot.as_str(),
            old[i].as_deref().unwrap(),
            w.value.as_str(),
        )
    };
    assert_eq!(change(0), ("draft", "\"\"", "\"•••\""));
    assert_eq!(change(1), ("dirty", "false", "true"));
    assert_eq!(change(2), ("error", "\"Try again\"", "\"\""));
    assert_eq!(change(3), ("message", "\"\"", "\"•••\""));
    fields.type_text("next secret");
    let turn = fields.engine.latest_turn().unwrap();
    let detail = fields.engine.detail(turn.index).unwrap();
    assert_eq!(fields.state("sent"), "next secret");
    let draft = turn.writes.iter().position(|w| w.slot == "draft").unwrap();
    assert_eq!(detail.old[draft].as_deref(), Some("\"•••\""));
    assert!(!format!("{turn:?} {detail:?}").contains("secret"));
}

#[cfg(exact_engine_development)]
#[test]
fn forgetting_the_edit_keeps_password_copies_hidden_until_replaced() {
    let mut fields = Fields::open(
        r#"type Form = { user: string, pin: string }

component App:
  state form = Form(user="reader", pin="")
  state sent = ""
  state hint = ""
  action edit(value: string):
    form = Form(user=form.user, pin="PIN=" + value)
    sent = value.trim()
    hint = "At least 8 characters"
  action update(e: KeyboardGeometryEvent):
    form = Form(user="updated", pin=form.pin)
  action clear:
    form = Form(user=form.user, pin="")
    sent = ""
  view:
    main keyboardgeometrychange=update:
      input type="password" input=edit aria-label="Password" testId="field"
      button "Clear" press=clear testId="clear"
"#,
    );
    fields.type_text("a");
    let turn = fields.engine.latest_turn().unwrap();
    let hint = turn.writes.iter().find(|w| w.slot == "hint").unwrap();
    assert_eq!(hint.value, "\"At least 8 characters\"");
    fields.type_text(" sample secret ");
    assert_eq!(fields.state("sent"), "sample secret");
    let engine = &mut fields.engine;
    let turn = engine.latest_turn().unwrap();
    assert!(!format!("{turn:?}").contains("secret"), "{turn:?}");
    assert_eq!(turn.writes[0].value, "[\"reader\",\"•••\"]");
    let mut sample = engine.viewport_sample();
    sample.keyboard_height = 200.;
    engine.resize_placed(sample, 200.);
    assert_eq!(engine.keyboard_settled(200.), Verdict::Accepted);
    engine.post(Event::Clock { by_ms: Some(1.) });
    assert_eq!(engine.run(), Verdict::Accepted);
    engine.forget_turns(engine.next_turn_index());
    assert_eq!(engine.turns(0).len(), 1);
    engine.replace_design_plan(&engine.plan().encode()).unwrap();
    fields.press("clear");
    let turn = fields.engine.latest_turn().unwrap();
    let old = &fields.engine.detail(turn.index).unwrap().old;
    assert_eq!(old[0].as_deref(), Some("[\"updated\",\"•••\"]"));
    assert_eq!(old[1].as_deref(), Some("\"•••\""));
    assert_eq!(turn.writes[0].value, "[\"updated\",\"\"]");
}
