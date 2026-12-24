//! Key presses and Enter that reach the local form.
use super::*;

#[test]
fn seeded_key_handler_cannot_spend_a_press() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let key_handler = r#"  action key(k: string, event: KeyboardEvent):
    if k == "F5":
      connect()
  view:
    column keydown=key "#;
    let source = UI
        .replace(ORIGIN, &origin)
        .replace("  view:\n    column keydown=cancelLeave ", key_handler);
    let plan = contract::compile(&source).unwrap();
    let local = Session::new(&plan, service(&origin)).unwrap();
    let mut window = Display::with_calls(plan, local, (440, 360), 96, || {}).unwrap();
    window.dispatch(Input::Expose, |f, _| Ok(f)).unwrap();
    window
        .dispatch(Input::Stroke("F5", Held::default(), false), |f, _| Ok(f))
        .unwrap();
    assert!(window.host.find("failed").is_some());
    listener.set_nonblocking(true).unwrap();
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[test]
fn seeded_enter_in_a_field_sends_the_local_form() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let source = r#"type Chunk = { content: string }
source listModels() -> Chunk:
  url "http://127.0.0.1:11434/api/tags"
source ask(prompt: string) -> Chunk:
  url "http://127.0.0.1:11434/api/chat"
  method "POST"
  body json
component App:
  mutation result as shape Chunk
  mutation reply as shape Chunk
  state draft = "tea"
  action edit(value: string):
    draft = value
  action models:
    send result = listModels()
  action submit:
    send reply = ask(draft)
  view:
    column:
      input value=draft input=edit submit=submit testId="message" aria-label="Message" maxlength=256 height=32
      button "Models" press=models
"#;
    let mut form = service(&origin);
    form.read.manifest = format!(r#"{{"grants":["net.fetch {origin}"]}}"#);
    let plan = contract::compile(&source.replace(ORIGIN, &origin)).unwrap();
    let mut app = Display::with_calls(plan, form, (440, 360), 96, || {}).unwrap();
    app.dispatch(Input::Expose, |f, _| Ok(f)).unwrap();
    app.host.submit(app.host.find("message").unwrap()).unwrap();
    let (_peer, body) = request(&listener, "POST /api/chat HTTP/1.1");
    assert_eq!(body, br#"{"prompt":"tea"}"#);
}
