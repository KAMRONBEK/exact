//! Commands that bring a row or an element into view.

use super::*;

#[cfg(any(exact_host_appkit, target_os = "ios"))]
#[test]
fn reveal_spacing_follows_the_new_style_and_stays_with_its_command() {
    let plan = contract::compile(
        r#"component App
  state wide = false
  action reveal
    wide = true
    scrollIntoView("target", block="nearest")
    scrollIntoView("other", block="end")
  task loaded mount
    after(10, reveal)
  view
    scroll width=320 height=180 scroll-padding-top="10%"
      column width=320 height=600
        scroll width=200 height=100 scroll-padding-left=(wide ? 16 : 8)
          column id="target" width=400 height=200 scroll-margin-bottom="-4px"
        column id="other" height=100
"#,
    )
    .unwrap();
    let mut host = grid_engine(&plan, 7, 180.);
    host.open("/").unwrap();
    let h = host.take_revision().unwrap().unwrap().header;
    let ack = Acknowledgement::new(h.session, h.revision, h.generation);
    assert_eq!(host.acknowledge(ack), Verdict::Accepted);
    assert_eq!(host.clock_due(Some(10.)), Some(Verdict::Accepted));
    let commands = if let Some(frame) = host.take_revision().unwrap() {
        let h = frame.header;
        let ack = Acknowledgement::new(h.session, h.revision, h.generation);
        assert_eq!(host.acknowledge(ack), Verdict::Accepted);
        host.take_acknowledged_host_commands(ack)
    } else {
        host.take_host_commands()
    };
    use HostCommand::{Reveal, RevealInsets};
    let [RevealInsets(target, [0, 0, -256, 0]), RevealInsets(inner, [0, 0, 0, 1024]), RevealInsets(outer, [1152, 0, 0, 0]), Reveal(first, _), RevealInsets(again, [1152, 0, 0, 0]), Reveal(second, _)] =
        commands.as_slice()
    else {
        panic!("wrong reveal spacing: {commands:?}");
    };
    assert_eq!(target, first);
    assert_eq!(outer, again);
    assert_ne!(inner, outer);
    assert_ne!(first, second);
}

#[cfg(any(exact_host_appkit, target_os = "ios"))]
#[test]
fn timed_list_reveal_publishes_its_row_before_the_host_command() {
    let plan = contract::compile(r#"component App
  action reveal
    scrollIntoView("threads", 199, block="center", behavior="instant")
  task loaded mount
    after(10, reveal)
  view
    list id="threads" testId="rows" listStyle="none" virtualized=true estimated-item-height=36 width=320 height=180 scroll-padding-top=72 scroll-padding-bottom=72
      for i in range(200) key=i
        view height=30 margin-top=6 scroll-margin-top=5 testId=`thread-${i}`
          text `Subject ${i}`
"#).unwrap();
    let mut host = grid_engine(&plan, 7, 180.);
    host.open("/").unwrap();
    let h = host.take_revision().unwrap().unwrap().header;
    let ack = Acknowledgement::new(h.session, h.revision, h.generation);
    assert_eq!(host.acknowledge(ack), Verdict::Accepted);
    assert!(host
        .session
        .as_ref()
        .unwrap()
        .target("thread-199")
        .is_none());
    #[cfg(exact_host_appkit)]
    let reads = host.view.sites.repeated_reads.get();
    assert_eq!(host.clock_due(Some(10.)), Some(Verdict::Accepted));
    let next = host
        .take_revision()
        .unwrap()
        .expect("mount the requested row");
    assert!(host
        .session
        .as_ref()
        .unwrap()
        .target("thread-199")
        .is_some());
    assert!(host.take_host_commands().is_empty());
    let h = next.header;
    let ack = Acknowledgement::new(h.session, h.revision, h.generation);
    assert_eq!(host.acknowledge(ack), Verdict::Accepted);
    let commands = host.take_acknowledged_host_commands(ack);
    // The margin is on the row inside the box that the list puts around it.
    let [HostCommand::RevealInsets(row, [-64, 0, 0, 0]), HostCommand::RevealInsets(list, [4608, 0, 4608, 0]), HostCommand::Reveal(
        id,
        RevealPosition::Align {
            block: 1,
            inline: 3,
            smooth: false,
        },
    )] = commands.as_slice()
    else {
        panic!("missing timed reveal: {commands:?}");
    };
    assert_eq!(row, id);
    assert_ne!(list, id);
    assert!(next.nodes.iter().any(|node| node.node == *id));
    assert!(host.take_host_commands().is_empty());
    #[cfg(exact_host_appkit)]
    {
        assert_eq!(
            reads, 2,
            "read each declaration once across the first window"
        );
        assert_eq!(
            host.view.sites.repeated_reads.get(),
            reads,
            "reread declarations after the jump"
        );
        // Repeating the projection with a cold cache must read both again.
        host.view.sites.repeated.get_mut().clear();
        in_place_equals_rebuild(&mut host);
        assert_eq!(host.view.sites.repeated_reads.get(), reads + 2);
    }
}

#[cfg(all(exact_native, exact_host_appkit))]
#[test]
fn frame_reveals_leave_ordered_commands_on_the_worker() {
    let plan = contract::compile("component App\n  view\n    text \"Row\"\n").unwrap();
    let mut host = crate::failure_tests::grid_engine(&plan, 1, 180.);
    let ack = Acknowledgement::new(1, 7, 3);
    let align = |smooth| {
        HostCommand::Reveal(
            2,
            RevealPosition::Align {
                block: 1,
                inline: 3,
                smooth,
            },
        )
    };
    // A focus can scroll the list too, so it must keep its place before or after the reveal.
    let placed = || HostCommand::Reveal(2, RevealPosition::Offset(0));
    for commands in [
        vec![align(true)],
        vec![HostCommand::Blur, placed()],
        vec![placed(), HostCommand::Focus(5)],
        vec![HostCommand::Blur, align(false)],
        vec![align(false), HostCommand::Focus(5)],
        vec![HostCommand::RevealTicket(1, TicketTarget::Shown), placed()],
    ] {
        host.window.in_flight_host_commands = Some((ack, commands.clone()));
        assert!(host.take_frame_reveals(ack).is_empty());
        assert_eq!(host.take_acknowledged_host_commands(ack), commands);
    }
    let reveals = vec![HostCommand::RevealInsets(1, [64; 4]), align(false)];
    host.window.in_flight_host_commands = Some((ack, reveals.clone()));
    host.view.dialogs.in_flight = Some((
        ack,
        vec![DialogCommand {
            target: 3,
            popover: None,
            action: DialogAction::Close,
        }],
    ));
    assert!(host.take_frame_reveals(ack).is_empty());
    host.view.dialogs.in_flight = None;
    assert!(host
        .take_frame_reveals(Acknowledgement::new(1, 6, 3))
        .is_empty());
    assert_eq!(host.take_frame_reveals(ack), reveals);
    assert!(host.take_acknowledged_host_commands(ack).is_empty());
    host.window.in_flight_host_commands = Some((ack, vec![placed()]));
    assert_eq!(host.take_frame_reveals(ack), [placed()]);
    assert!(host.take_acknowledged_host_commands(ack).is_empty());
}

#[cfg(all(exact_native, exact_host_appkit))]
#[test]
fn a_list_that_mounts_at_a_saved_row_stands_there_in_its_first_picture() {
    let plan = contract::compile(r#"component App
  state open = false
  action restore
    open = true
    scrollIntoView("feed", 40, offset=10, behavior="instant")
  task back mount
    after(10, restore)
  view
    column width=320 height=180
      if open
        list id="feed" listStyle="none" virtualized=true estimated-item-height=36 width=320 height=180 scrollTop=1000000
          for i in range(200) key=i
            view height=36 testId=`row-${i}`
              text `Row ${i}`
"#).unwrap();
    let mut host = crate::failure_tests::grid_engine(&plan, 7, 180.);
    host.open("/").unwrap();
    let h = host.take_revision().unwrap().unwrap().header;
    let ack = Acknowledgement::new(h.session, h.revision, h.generation);
    assert_eq!(host.acknowledge(ack), Verdict::Accepted);
    assert_eq!(host.clock_due(Some(10.)), Some(Verdict::Accepted));
    let next = host.take_revision().unwrap().expect("mount the list");
    let row = host.session.as_ref().unwrap().target("row-40");
    assert!(row.is_some(), "the saved row is in the first picture");
    let h = next.header;
    let ack = Acknowledgement::new(h.session, h.revision, h.generation);
    // Without this command the host first shows the list at its end, where no row is mounted.
    let reveals = host.take_frame_reveals(ack);
    assert!(
        matches!(reveals.as_slice(), [HostCommand::Reveal(_, RevealPosition::Offset(bits))] if f32::from_bits(*bits) == 10.),
        "{reveals:?}"
    );
}

#[test]
fn command_only_drain_waits_while_a_scene_is_in_flight() {
    let plan = contract::compile("component App\n  view\n    text \"Inbox\"\n").unwrap();
    let mut host = grid_engine(&plan, 7, 640.);
    host.open("/").unwrap();
    let h = host.take_revision().unwrap().unwrap().header;
    // Another turn can finish after main takes a frame but before it acknowledges it.
    host.window
        .pending_host_commands
        .push(state::PendingHostCommand::Blur);
    assert!(host.take_revision().unwrap().is_none());
    assert!(host.take_host_commands().is_empty());
    let ack = Acknowledgement::new(h.session, h.revision, h.generation);
    assert_eq!(host.acknowledge(ack), Verdict::Accepted);
    assert!(host.take_acknowledged_host_commands(ack).is_empty());
    assert!(host.take_revision().unwrap().is_none());
    assert_eq!(host.take_host_commands(), [HostCommand::Blur]);
    assert!(host.take_host_commands().is_empty());
}

#[cfg(exact_host_appkit)]
#[test]
fn a_missing_document_reports_once_and_sends_no_scroll() {
    let plan = contract::compile(
        r#"component App:
  action down:
    scrollBy(0, 120)
  view:
    scroll height=100:
      button "Down" press=down
      text "Body" height=400 flex-shrink=0
"#,
    )
    .unwrap();
    let mut host = grid_engine(&plan, 7, 640.);
    host.open("/").unwrap();
    present_revision(&mut host, 7);
    host.act_by_name("down", &[]).unwrap();
    assert!(host.take_host_commands().is_empty());
    assert_eq!(host.next_limit().as_deref(), Some(NO_DOCUMENT_SCROLLER));
    assert!(host.next_limit().is_none());
}

#[cfg(all(exact_host_appkit, not(exact_native)))]
#[test]
fn page_scroll_resolves_the_document_after_an_incremental_change() {
    let plan = contract::compile(
        r#"component App:
  state title = "Before"
  action down:
    title = "After"
    scrollBy(0, 120)
  view:
    scroll document height=100:
      button title press=down
      text "Body" height=400 flex-shrink=0
"#,
    )
    .unwrap();
    let mut host = grid_engine(&plan, 7, 640.);
    host.open("/").unwrap();
    present_revision(&mut host, 7);
    host.act_by_name("down", &[]).unwrap();
    let h = host.take_revision().unwrap().unwrap().header;
    assert_eq!(h.whole, 0);
    let ack = Acknowledgement::new(h.session, h.revision, h.generation);
    assert_eq!(host.acknowledge(ack), Verdict::Accepted);
    let commands = host.take_acknowledged_host_commands(ack);
    assert_eq!(
        commands,
        [HostCommand::ScrollBy(
            host.document_scrollers()[0],
            [0, 120f32.to_bits()]
        )]
    );
}
