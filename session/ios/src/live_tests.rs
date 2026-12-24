//! An app on live time on a real simulator (LLP 1172.025).
use super::*;

#[test]
#[ignore = "uses the simulator's monotonic clock and UIKit scroll reports"]
fn live_ios_open_times_scroll_reports_and_wakes_without_clock_input() {
    use exact_session_host::{ScrollMotion, StagedStyle, Through};
    let scratch = caltrain::Scratch::new();
    let app = scratch.0.join("app");
    fs::create_dir_all(&app).unwrap();
    fixture_manifest(&app, "Live pager", "live-pager");
    fs::write(
        app.join("app.contract"),
        include_str!("../../../apple/development/tests/live.contract"),
    )
    .unwrap();
    let mut host = scratch.launch_from("live-pager", &app).unwrap();
    let bad = host.send(Record::OpenLive("/bad".into()));
    assert!(
        matches!(bad.result, Ok(Answered::Opened(Err(_)))),
        "{bad:?}"
    );
    assert!(host.send(Record::Open("/".into())).result.is_err());
    assert!(matches!(
        host.send(Record::Relaunch).result,
        Ok(Answered::Relaunched)
    ));
    let bad = host.send(Record::Open("/bad".into()));
    assert!(
        matches!(bad.result, Ok(Answered::Opened(Err(_)))),
        "{bad:?}"
    );
    let held = host.send(Record::OpenLive("/".into())).result.unwrap_err();
    assert!(
        held.message.contains("Close the replayable host"),
        "{held:?}"
    );
    assert!(matches!(
        host.send(Record::Relaunch).result,
        Ok(Answered::Relaunched)
    ));
    let answer = host.send(Record::OpenLive("/".into()));
    assert!(
        matches!(answer.result, Ok(Answered::Opened(Ok(_)))),
        "{answer:?}"
    );
    let read = |host: &mut Ios, id: &str| {
        let reply = host.send(Record::Texts(id.into()));
        let Ok(Answered::Texts(values)) = reply.result else {
            panic!("{reply:?}")
        };
        values[0].parse::<f64>().unwrap()
    };
    let until = Instant::now() + Duration::from_secs(30);
    while read(&mut host, "fired") == 0. {
        assert!(Instant::now() < until, "the native timer did not fire");
        std::thread::sleep(Duration::from_millis(50));
    }
    for _ in 0..2 {
        let answer = host.send(Record::Scroll {
            test_id: "s".into(),
            motion: ScrollMotion::By(300.),
        });
        assert!(
            matches!(
                answer.result,
                Ok(Answered::Scrolled {
                    through: Through::Platform,
                    ..
                })
            ),
            "{answer:?}"
        );
    }
    assert!(read(&mut host, "took") > 0.);
    live_frames::check(&mut host);
    let edit = host.staged_style(Record::Url, "", Box::new(|| Ok(())));
    assert!(edit.err().unwrap().1.message.contains("live iOS host"));
    assert!(host.journal.is_empty());
}

#[test]
#[ignore = "reads UIKit while a native timer changes it on one real iOS simulator"]
fn a_live_read_answers_at_the_revision_it_saw() {
    let scratch = caltrain::Scratch::new();
    let app = scratch.0.join("app");
    fs::create_dir_all(&app).unwrap();
    fixture_manifest(&app, "Live reads", "live-reads");
    fs::write(
        app.join("app.contract"),
        r##"component App
  state count = 0
  action tick
    count = count + 1
  task timer mount
    every(10, tick)
  view
    column
      text `${count}` testId="count" color=(count % 2 == 0 ? "#000000" : "#ffffff")
"##,
    )
    .unwrap();
    let mut host = scratch.launch_from("live-reads", &app).unwrap();
    let opened = host.send(Record::OpenLive("/".into()));
    assert!(
        matches!(opened.result, Ok(Answered::Opened(Ok(_)))),
        "{opened:?}"
    );
    // Each tick commits one revision, so a count names the revision that shows it.
    let mut mount = None;
    let mut counts = std::collections::BTreeSet::new();
    for _ in 0..300 {
        let answer = host.send(Record::Texts("count".into()));
        let Ok(Answered::Texts(texts)) = answer.result else {
            panic!("{answer:?}")
        };
        let count = texts[0].parse::<u64>().unwrap();
        counts.insert(count);
        assert_eq!(answer.at.applied, answer.at.presented);
        let mount = *mount.get_or_insert(answer.at.presented - count);
        assert_eq!(answer.at.presented - count, mount, "count {count}");

        let answer = host.send(Record::Style {
            test_id: "count".into(),
            property: "text_color".into(),
        });
        let even = (answer.at.presented - mount) % 2 == 0;
        let colour = serde_json::to_string(&answer.result.unwrap()).unwrap();
        let expected = if even { "#000000" } else { "#ffffff" };
        assert!(colour.contains(expected), "{colour} at {:?}", answer.at);
    }
    assert!(counts.len() > 10, "the timer ran between reads: {counts:?}");
}

#[test]
#[ignore = "refuses a frame after a live navigation on one real iOS simulator"]
fn no_read_answers_for_a_refused_live_frame() {
    let scratch = caltrain::Scratch::new();
    let app = scratch.0.join("app");
    fs::create_dir_all(&app).unwrap();
    fixture_manifest(&app, "Live refusal", "live-refusal");
    fs::write(
        app.join("app.contract"),
        include_str!("../tests/support/refused_frame.contract"),
    )
    .unwrap();
    let mut host = scratch.launch_from("live-refusal", &app).unwrap();
    let opened = host.send(Record::OpenLive("/".into()));
    assert!(
        matches!(opened.result, Ok(Answered::Opened(Ok(_)))),
        "{opened:?}"
    );
    let refused = host.send(Record::OpenLive("/invalid".into()));
    let refused = refused.result.unwrap_err();
    for part in ["names multiple nodes in its route", "Close the host"] {
        assert!(refused.message.contains(part), "{refused:?}");
    }
    for record in [
        Record::Url,
        Record::Texts("ready".into()),
        Record::OpenLive("/".into()),
    ] {
        let answer = host.send(record);
        assert!(answer.result.is_err(), "{answer:?}");
    }
    let why = host.send(Record::Build).result.unwrap_err();
    assert!(why.message.contains("close the host"), "{why:?}");
}
