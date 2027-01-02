//! What moves in the windows of an app with packages, with and without a collection.
use super::*;

/// Each box fades once for its button. The other pulses from the start.
const NOTES: &str = r#"keyframes pulse:
  from opacity=0.2
  to opacity=0.8
routes nav:
  home "/"
  note "/notes/:id"
type Note = { id: string, title: string }
collection notes: Note key id origin:
  order (id)
component App:
  state away = false
  action leave:
    away = true
    write notes.add(Note(title="Two teas"))
  action copy:
    copyText("Two teas")
  action another:
    openWindow(path("note", "1"), reuse=false)
  view:
    column:
      text `at ${top(nav).name}`
      box opacity=(away ? 0 : 1) transition="opacity 1s linear":
        text "Fades"
      box animation="pulse 1s linear infinite alternate":
        text "Pulses"
      button "Leave" press=leave
      button "Copy" press=copy
      button "Open" press=another
      list virtualized=true height=96 estimated-item-height=48:
        for n in notes:
          row height=48:
            text n.title
"#;

/// `NOTES` without what `cut` names.
fn without(cut: &[&str]) -> String {
    let lines = NOTES.lines().filter(|l| !cut.iter().any(|c| l.contains(c)));
    lines.map(|l| format!("{l}\n")).collect()
}

/// How much of the element that says `text` shows through the boxes around it.
fn opacity(window: &Window, text: &str) -> f64 {
    let at = label(window.upcast_ref(), text).unwrap().upcast();
    std::iter::successors(Some(at), |w: &gtk4::Widget| w.parent())
        .map(|w| w.opacity())
        .product()
}

/// Presses "Leave" and sees both boxes between their ends.
async fn moves(window: &Window, saves: bool) {
    assert_eq!(opacity(window, "Fades"), 1.);
    button(window, "Leave").emit_clicked();
    let (mut fades, mut pulses) = (0, Vec::new());
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let now = opacity(window, "Fades");
        if now == 0. {
            break;
        }
        assert!(Instant::now() < end, "the box still shows at {now}");
        fades += usize::from((0.2..0.8).contains(&now));
        pulses.push(opacity(window, "Pulses"));
        glib::timeout_future(Duration::from_millis(20)).await;
    }
    assert!(fades > 2, "the box jumped to its end");
    let within = pulses.iter().filter(|now| (0.25..0.75).contains(*now));
    assert!(within.count() > 2, "{pulses:?}");
    if saves {
        let row = || label(window.upcast_ref(), "Two teas");
        until("the row", row).await;
    }
}

/// Packs `source` and opens it with `run`, while `hand` uses it.
fn opens(
    source: &str,
    hand: impl std::future::Future<Output = ()> + 'static,
    run: impl FnOnce(&Path, &[u8], &[u8]) -> Result<(), String>,
) {
    let root = tempfile::tempdir().unwrap();
    write(root.path(), source);
    let file = root.path().join("app.contract");
    let (plan, linked) = match source.contains("collection ") {
        true => {
            let compiled = contract::compile_path_collection_mapped(&file).unwrap();
            let linked = api::providers::Linked {
                collection: Some(compiled.envelope),
                ..Default::default()
            };
            let envelope = linked.envelope_for(false).unwrap().unwrap();
            (envelope.into_plan(), linked)
        }
        false => (contract::compile_path(&file).unwrap(), Default::default()),
    };
    let (bundle, release) = describe(root.path(), &plan, linked);
    let release = serde_json::to_vec(&release).unwrap();
    let done = Rc::new(Cell::new(false));
    let end = done.clone();
    gtk4::init().unwrap();
    gtk4::Settings::default()
        .unwrap()
        .set_gtk_enable_animations(true);
    glib::MainContext::default().spawn_local(async move {
        hand.await;
        end.set(true);
    });
    // The main loop would run on after a failure.
    let report = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        report(info);
        std::process::exit(1);
    }));
    run(root.path(), &bundle, &release).unwrap();
    assert!(done.get());
}

fn one_window(root: &Path, bundle: &[u8], release: &[u8]) -> Result<(), String> {
    present_providers(embedded(bundle, release, root))
}

#[test]
#[ignore = "requires a GTK display"]
fn seeded_an_app_with_a_collection_and_packages_plays_its_motion() {
    let name = "motion::seeded_an_app_with_a_collection_and_packages_plays_its_motion";
    if !alone_at(name, |_| ()) {
        return;
    }
    let hand = async {
        let window = shown("at home").await;
        moves(&window, true).await;
        window.close();
    };
    let source = without(&["another", "openWindow"]);
    opens(&source, hand, one_window);
}

#[test]
#[ignore = "requires a GTK display"]
fn seeded_an_app_with_packages_plays_its_motion() {
    let name = "motion::seeded_an_app_with_packages_plays_its_motion";
    if !alone_at(name, |_| ()) {
        return;
    }
    let hand = async {
        let window = shown("at home").await;
        moves(&window, false).await;
        window.close();
    };
    let source = without(&[
        "another",
        "openWindow",
        "type Note",
        "collection",
        "order",
        "write",
        "list ",
        "for n",
        "row ",
        "n.title",
    ]);
    opens(&source, hand, one_window);
}

#[test]
#[ignore = "requires a GTK display"]
fn seeded_each_window_over_a_collection_beside_packages_plays_its_motion() {
    let name = "motion::seeded_each_window_over_a_collection_beside_packages_plays_its_motion";
    if !alone_at(name, |_| ()) {
        return;
    }
    let hand = async {
        let first = shown("at home").await;
        button(&first, "Open").emit_clicked();
        let second = shown("at note").await;
        moves(&second, true).await;
        moves(&first, true).await;
        first.close();
        second.close();
    };
    opens(NOTES, hand, |root, bundle, release| {
        let (app, plan) = api::providers::decode(bundle, Sha256::digest(bundle).into())?;
        let linked = || {
            Ok(Linked {
                release,
                packages: vec![],
                factories: &[],
            })
        };
        let launch = Launch {
            folder: Some(root),
            ..Default::default()
        };
        provider_windows(app, plan, linked, launch)
    });
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_an_app_with_packages_takes_a_swipe() {
    use crate::desktop::layers::tests::{labelled, xdotool, Hand};
    let name = "motion::seeded_an_app_with_packages_takes_a_swipe";
    if !alone_at(name, |_| ()) {
        return;
    }
    let source = r#"component App:
  state swipes = 0
  action count:
    swipes = swipes + 1
  action copy:
    copyText("Two teas")
  view:
    column width=300 height=300:
      column width=240 height=60 gesture="swipe(both, knee=64)" swiperight=count:
        text "Pad"
      text `Swipes ${swipes}`
      button "Copy" press=copy
"#;
    let hand = async {
        let hand = Hand::opened("Swipes 0").await;
        let pad = labelled(hand.0.upcast_ref(), "Pad").unwrap();
        hand.over(&pad, 0.5, &["mousedown", "1"]).await;
        for _ in 0..4 {
            xdotool(&["mousemove_relative", "--sync", "25", "0"]).await;
            glib::timeout_future(Duration::from_millis(50)).await;
        }
        xdotool(&["mouseup", "1"]).await;
        hand.shows("Swipes 1").await;
        hand.0.close();
    };
    opens(source, hand, one_window);
}
