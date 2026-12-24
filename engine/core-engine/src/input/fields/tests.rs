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
fn found<const SELECT: u32>(field: &str) -> usize {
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
    super::declared::<SELECT>(&plan).len()
}

/// A release product selects the bits that its plan needs. One with a fixed
/// password field needs no carried column.
#[cfg(exact_native)]
#[test]
fn a_product_with_only_a_fixed_password_field_finds_it() {
    assert_eq!(found::<PROPERTY_WORDS>(r#"input type="password""#), 1);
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
        assert_eq!(found::<CARRIED>(field), 0, "{field}");
    }
    let toggled = r#"input type=(open ? "text" : "password")"#;
    assert_eq!(found::<CARRIED>(toggled), 1);
}
