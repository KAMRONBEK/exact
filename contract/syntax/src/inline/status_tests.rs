use crate::ast::Expr;
use crate::Node;

#[test]
fn a_row_status_reads_the_let_around_its_key() {
    let source = r#"component App:
  state ids = ["a", "b"]
  view:
    let prefix = ids.map(id => id).join("-")
    column:
      for id in ids key=`${prefix}-${id}`:
        Row(id=id)

component Row(id: string):
  resource item = read(id) as shape string
  state saved = false
  action save:
    saved = current(item)
  view:
    button `${pending(item)}|${saved}` press=save
"#;
    let file = crate::parse(source).unwrap();
    let app = super::expand(&file).unwrap();
    let view = Node::walk(&app.root.view);
    let copies = view
        .flat_map(Node::exprs)
        .flat_map(Expr::walk)
        .filter(|e| matches!(e, Expr::Let { name, .. } if name.starts_with("prefix")));
    assert_eq!(copies.count(), 0);
}
