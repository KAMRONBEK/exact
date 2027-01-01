//! Popovers that actions open beside an account's collection.
use super::*;

#[test]
fn a_row_of_an_account_opens_a_popover_whose_toggle_writes() {
    let source = fixture::NOTES
        .replace(
            "  action add:",
            r#"  action more(n: Note):
    showPopover("options", source=`more-${n.id}`)
  action less:
    hidePopover("options")
  action told(e: ToggleEvent):
    write heard = notes.add(Note(title=`Options ${e.newState}`, updatedAt=(wall.epochAtZero + performanceNow())))
  action add:"#,
        )
        .replace(
            "        list virtualized=true",
            r#"        column id="options" popover="auto" toggle=told:
          button "Hide" press=less
        list virtualized=true"#,
        )
        .replace(
            "              button press=open(n)",
            r#"              button "More" id=`more-${n.id}` press=more(n)
              button press=open(n)"#,
        );
    assert_eq!(source.matches("options").count(), 3);
    signed_in(&source, |input, pages, list, _, _| {
        let send = |a| input.send(a).unwrap();
        send(Action::Edit(
            target(&list, "New note").unwrap(),
            1,
            "first".into(),
        ));
        send(Action::Press(target(&list, "Add note").unwrap()));
        let row = wait_for(input, pages, |f| {
            target(f, "More").is_some() && target(f, "Adding…").is_none()
        });
        send(Action::Presented(row.receipt.id));
        send(Action::Press(target(&row, "More").unwrap()));
        // The new note arrives while the popover is open.
        let open = wait_for(input, pages, |f| {
            note_ids(f).len() == 2 && target(f, "Options open").is_some()
        });
        let hide = target(&open, "Hide").expect("the popover stays open");
        send(Action::Presented(open.receipt.id));
        send(Action::Press(hide));
        let closed = wait_for(input, pages, |f| target(f, "Options closed").is_some());
        assert!(target(&closed, "Hide").is_none());
        assert_eq!(note_ids(&closed).len(), 3);
    });
}
