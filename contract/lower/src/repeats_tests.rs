//! The warnings of a view whose places share lists of nodes.

use crate::cx::LowerCx;
use crate::warnings::{refusals_view, with_text_styles, TextStyles};
use crate::LowerError;
use contract_syntax::{Expr, Node, Nodes, Span};
use contract_types::Checked;

/// What can stand around a place. Each changes what some check says of the nodes in it.
const AROUND: &str = r##"component Around()
  slot
  view
    column
      children
    scroll height=100
      children
    column height=400
      column flex=1
        children
    column font-size="10px"
      children
    button press=go aria-label="Open"
      children
    for item in items key=item
      row
        children
    svg viewBox="0 0 8 8"
      children
    column background="AccentColor" color="#ffffff" border="1px solid #123456"
      children
    column role="menu" popover="auto" id="more"
      children
    column press=go appearance="none" role="group"
      children
    if n > 12
      children
    if !pending(note)
      children
"##;

/// Nodes for the checks whose answer depends on what is around them. The `if` has the places hold
/// one list of them: it stands between the list and the element around a place.
const PAGE: &str = r##"source noteOf(id: string) -> string
  url "https://notes.example/notes/{id}"
source rename(id: string, title: string) -> string
  url "https://notes.example/notes/{id}"
  method "PATCH"
component App
  state n = 1
  state quiet = false
  state items = ["a", "b"]
  state word = ""
  state openId = ""
  resource note = noteOf(openId) when openId != ""
  mutation saved as shape string
  action type(v: string)
    word = v
  action open(id: string)
    openId = id
  action save(title: string)
    send saved = rename(openId, title)
  action go
    n = n + 1
  view
    if word == ""
      text `${n} items`
      button press=go height=44
        text "Save the file"
      scroll flex=1
        text "Long"
      column padding=10 width="100%"
        text "Wide" width=90 color="#101010"
      column align-self="center"
        text "Middle"
      row delete=go
        text "Row"
      input value=word input=type
      column background-color="red"
        :active:
          opacity=0.5
      for other in items key=other
        if items.filter(x => x == other).length > 0
          text other
      button press=go
        image "symbol:trash"
      button "Open" press=open("a")
      button "Save" press=save(note)
      text "Title" color="#ffffff"
"##;

/// `inner` at each place of `around`, which then hold the same lists.
fn fill(around: &[Node], inner: &[Node]) -> Nodes {
    let place = |node: &Node| match node {
        Node::Children { .. } => inner.to_vec(),
        node => {
            let mut node = node.clone();
            for (list, _) in node.scoped_child_lists_mut() {
                *list = fill(list, inner);
            }
            vec![node]
        }
    };
    around.iter().flat_map(place).collect()
}

/// Each place with nodes of its own.
fn apart(nodes: &[Node]) -> Nodes {
    let mut nodes = nodes.to_vec();
    for (list, _) in nodes.iter_mut().flat_map(Node::scoped_child_lists_mut) {
        *list = apart(list);
    }
    nodes.into()
}

fn findings(checked: &Checked<'_>) -> Vec<LowerError> {
    let mut all = Vec::new();
    for host in ["ios", "web"] {
        let cx = LowerCx {
            shortcut_platform: Some(host),
            named_host: Some(host),
            ios_target: host == "ios",
            ..Default::default()
        };
        let (refused, described) = refusals_view(checked.file, &checked.expanded, &cx);
        all.extend(crate::error::distinct_errors(refused));
        all.extend(described.into_iter().map(|(error, _)| error));
        all.extend(with_text_styles(
            &cx,
            checked,
            &TextStyles::new(),
            Vec::new(),
        ));
    }
    all
}

/// An `if` with `a` around `inner` in one arm and `b` in the other.
fn either(a: &Node, b: &Node, inner: &[Node]) -> Vec<Node> {
    vec![Node::When {
        tag: 0,
        cond: Expr::Bool(true, Span::default()),
        then: fill(std::slice::from_ref(a), inner),
        otherwise: fill(std::slice::from_ref(b), inner),
        span: Span::default(),
    }]
}

#[test]
fn what_is_around_a_shared_list_still_counts() {
    let around = contract_syntax::parse(AROUND).unwrap();
    let around = &around.components[0].view;
    let file = contract_syntax::parse(PAGE).unwrap();
    let mut checked = contract_types::check(&file, crate::is_module_tag).unwrap();
    checked.expanded.repeats = true;
    let inner = std::mem::take(&mut checked.expanded.root.view);
    let mut of = |view| {
        checked.expanded.root.view = view;
        findings(&checked)
    };
    for a in around.iter() {
        for b in around.iter() {
            let view = either(a, b, &inner);
            let own = apart(&view).to_vec();
            assert_eq!(of(view), of(own), "{a:?}, then {b:?}");
        }
    }
}

#[test]
fn a_shared_list_is_read_once_however_many_places_hold_it() {
    let (done, wait) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let around = contract_syntax::parse(AROUND).unwrap();
        let around = &around.components[0].view;
        let file = contract_syntax::parse(PAGE).unwrap();
        let mut checked = contract_types::check(&file, crate::is_module_tag).unwrap();
        checked.expanded.repeats = true;
        for level in 0..40 {
            let inner = std::mem::take(&mut checked.expanded.root.view);
            let arm = |n: usize| &around[n % around.len()];
            checked.expanded.root.view = either(arm(level), arm(level + 1), &inner);
        }
        let _ = done.send(findings(&checked).len());
    });
    // A walk of all 2^40 places does not end.
    let found = wait.recv_timeout(std::time::Duration::from_secs(60));
    assert!(found.is_ok_and(|found| found > 0), "{found:?}");
}
