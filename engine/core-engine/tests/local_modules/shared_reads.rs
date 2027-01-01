//! Two readers of one question share its call, its values and its end.
use super::*;

const TWO_READERS: &str = r#"use observeDeck, Sample from "local/meter"
component App:
  state query = "red"
  state listed = true
  state counted = true
  resource page = observeDeck(deckID="birds", search=query) when listed as shape Sample else empty()
  resource total = observeDeck(deckID="birds", search="red") when counted as shape Sample else empty()
  action search(value: string):
    query = value
  action list(on: bool):
    listed = on
  action count(on: bool):
    counted = on
  action close:
    listed = false
    counted = false
  action again:
    refresh page
  action recount:
    refresh total
  action reopen:
    listed = true
    refresh page
  action back:
    query = "red"
    refresh page
  view:
    column:
      text `${page.code} ${pending(page)} ${failed(page)} ${current(page)}` testId="page"
      text `${total.code} ${pending(total)} ${failed(total)} ${current(total)}` testId="total"
      button "Red" press=search("red") testId="red"
      button "Blue" press=search("blue") testId="blue"
      button "Open list" press=list(true) testId="open-list"
      button "Close list" press=list(false) testId="close-list"
      button "Open count" press=count(true) testId="open-count"
      button "Close count" press=count(false) testId="close-count"
      button "Close" press=close testId="close"
      button "Refresh" press=again testId="refresh"
      button "Refresh count" press=recount testId="refresh-count"
      button "Reopen" press=reopen testId="reopen"
      button "Back" press=back testId="back"
"#;

/// What a provider sees: the calls that start and the tickets that end.
#[derive(Default)]
struct Provider {
    running: Vec<(String, Capability)>,
    starts: Vec<String>,
    ends: Vec<String>,
}

impl Provider {
    fn pump(&mut self, engine: &mut CoreEngine) {
        for call in engine.released_calls() {
            let Value::List(args) = Value::from_bytes(&call.args).unwrap() else {
                panic!("arguments form a list")
            };
            let Value::Record(fields) = &args[0] else {
                panic!("a stream takes one record")
            };
            let search = fields[1].as_str().unwrap().to_owned();
            self.starts.push(search.clone());
            self.running.push((search, call.capability));
        }
        let cancelled = engine.take_cancelled();
        self.running.retain(|(search, cap)| {
            let ended = cancelled.contains(&cap.ticket());
            assert_eq!(ended, !engine.accepts_reply(cap), "{search}");
            if ended {
                self.ends.push(search.clone());
            }
            !ended
        });
    }

    fn call(&self, search: &str) -> &Capability {
        let mut calls = self.running.iter().filter(|(s, _)| s == search);
        let (_, cap) = calls.next().expect("a running call");
        assert!(calls.next().is_none(), "one call for each question");
        cap
    }

    fn seen(&mut self) -> String {
        let mut seen: Vec<_> = self.starts.drain(..).map(|s| format!("+{s}")).collect();
        seen.extend(self.ends.drain(..).map(|s| format!("-{s}")));
        seen.join(" ")
    }
}

fn publish(engine: &mut CoreEngine, cap: &Capability, sequence: u64, code: &str) {
    assert_eq!(
        engine.publish_module_value(cap, sequence, sample(code)),
        Verdict::Accepted,
        "{code}"
    );
}

#[test]
fn two_readers_of_one_question_share_a_call_that_ends_with_the_last() {
    // Each path presses its buttons in order and names what the provider sees of each one.
    for path in [
        &[("blue", "+blue"), ("close-count", "-red")][..],
        &[("close-list", ""), ("close-count", "-red")],
        &[("close-count", ""), ("close-list", "-red")],
        &[("close", "-red")],
        &[("blue", "+blue"), ("red", "-blue"), ("close", "-red")],
        &[("close-count", ""), ("open-count", ""), ("close", "-red")],
        &[("close-list", ""), ("open-list", ""), ("close", "-red")],
    ] {
        let (_, mut engine, _) = boot_with_source(TWO_READERS);
        let mut provider = Provider::default();
        provider.pump(&mut engine);
        assert_eq!(provider.seen(), "+red");
        let red = provider.call("red").clone();
        publish(&mut engine, &red, 1, "robin1");
        expect_text(&mut engine, "page", "robin1 false false true");
        expect_text(&mut engine, "total", "robin1 false false true");

        let (mut listed, mut counted, mut query) = (true, true, "red");
        let mut sequence = 1;
        for (button, seen) in path {
            press(&mut engine, button);
            provider.pump(&mut engine);
            assert_eq!(provider.seen(), *seen, "{path:?} {button}");
            match *button {
                "close" => (listed, counted) = (false, false),
                "close-list" => listed = false,
                "open-list" => listed = true,
                "close-count" => counted = false,
                "open-count" => counted = true,
                other => query = other,
            }
            // A reader that joins shows the latest value before the provider sends another.
            let expect = |engine: &mut CoreEngine, code: &str| {
                for (id, reads) in [("page", listed && query == "red"), ("total", counted)] {
                    if reads {
                        expect_text(engine, id, &format!("{code} false false true"));
                    }
                }
            };
            sequence += 1;
            if counted || listed && query == "red" {
                expect(&mut engine, &format!("robin{}", sequence - 1));
                publish(&mut engine, &red, sequence, &format!("robin{sequence}"));
                expect(&mut engine, &format!("robin{sequence}"));
            } else {
                let late = engine.publish_module_value(&red, sequence, sample("late"));
                assert_eq!(late, Verdict::Cancelled);
            }
            if *button == "blue" {
                publish(&mut engine, provider.call("blue"), 1, "jay");
                expect_text(&mut engine, "page", "jay false false true");
            }
        }
    }
}

#[test]
fn refreshing_one_reader_restarts_the_shared_call_for_both() {
    for refresher in ["list opened the call", "count opened the call"] {
        let (_, mut engine, _) = boot_with_source(TWO_READERS);
        let mut provider = Provider::default();
        provider.pump(&mut engine);
        let mut sequence = 1;
        if refresher.starts_with("count") {
            // The list leaves and comes back, so that the call is the count's.
            press(&mut engine, "close");
            press(&mut engine, "open-count");
            provider.pump(&mut engine);
            press(&mut engine, "open-list");
            provider.pump(&mut engine);
        }
        provider.seen();
        let first = provider.call("red").clone();
        publish(&mut engine, &first, sequence, "robin");
        press(&mut engine, "refresh");
        provider.pump(&mut engine);
        assert_eq!(provider.seen(), "+red -red", "{refresher}");
        let second = provider.call("red").clone();
        assert_ne!(first.ticket(), second.ticket());
        expect_text(&mut engine, "page", "robin true false false");
        expect_text(&mut engine, "total", "robin false false true");

        // The replaced call has no effect, also on a reader that keeps its first ticket.
        sequence += 1;
        assert_eq!(
            engine.publish_module_value(&first, sequence, sample("late")),
            Verdict::Cancelled
        );
        assert_eq!(engine.deliver(&first, unavailable()), Verdict::Cancelled);
        expect_text(&mut engine, "total", "robin false false true");
        publish(&mut engine, &second, 1, "kite");
        expect_text(&mut engine, "page", "kite false false true");
        expect_text(&mut engine, "total", "kite false false true");

        press(&mut engine, "close");
        provider.pump(&mut engine);
        assert_eq!(provider.seen(), "-red", "{refresher}");
    }
}

#[test]
fn a_reader_that_leaves_and_returns_between_two_takes_rejoins_the_running_call() {
    // The host takes its calls at a bar and after the last press of a path. A closed resource has
    // nothing to refresh.
    for (path, seen, page) in [
        (&["close-list", "open-list"][..], "", true),
        (&["blue", "red"], "", true),
        (&["close-list", "open-list", "close-list"], "", false),
        (
            &["close-list", "open-list", "close-list", "open-list"],
            "",
            true,
        ),
        (&["close-list", "refresh", "open-list"], "", true),
        (&["refresh"], "+red -red", true),
        (&["close-list", "open-list", "refresh"], "+red -red", true),
        (&["refresh", "close-list", "open-list"], "+red -red", true),
        (&["refresh", "close-list"], "+red -red", false),
        // Nobody read the call for a while.
        (&["close", "open-list", "open-count"], "+red -red", true),
        // Two refreshes before the provider sees the first need one call.
        (&["refresh", "refresh"], "+red -red", true),
        // One action returns to the question and refreshes it.
        (&["close-list", "reopen"], "+red -red", true),
        (&["blue", "back"], "+red -red", true),
        // The take before the bar saw the list closed or at another question.
        (&["close-list", "|", "open-list"], "", true),
        (
            &["close-list", "|", "open-list", "refresh"],
            "+red -red",
            true,
        ),
        (
            &["close-list", "|", "open-list", "refresh", "close-list"],
            "+red -red",
            false,
        ),
        (&["blue", "|", "red", "refresh"], "+red -red -blue", true),
        // Both readers are new, so the call that opens is already fresh.
        (
            &["close", "|", "open-count", "open-list", "refresh"],
            "+red",
            true,
        ),
    ] {
        let (_, mut engine, _) = boot_with_source(TWO_READERS);
        let mut provider = Provider::default();
        provider.pump(&mut engine);
        let first = provider.call("red").clone();
        publish(&mut engine, &first, 1, "robin");
        provider.seen();
        for button in path {
            if *button == "|" {
                provider.pump(&mut engine);
                provider.seen();
            } else {
                press(&mut engine, button);
            }
        }
        provider.pump(&mut engine);
        assert_eq!(provider.seen(), seen, "{path:?}");
        let red = provider.call("red").clone();
        let sequence = if seen.is_empty() {
            assert_eq!(red.ticket(), first.ticket(), "{path:?}");
            expect_text(&mut engine, "total", "robin false false true");
            if page {
                expect_text(&mut engine, "page", "robin false false true");
            }
            2
        } else {
            if page {
                let node = find(&mut engine, "page");
                let shown = engine.sync(Question::Text { node }).unwrap();
                let Answered::Texts(shown) = shown else {
                    panic!("a text")
                };
                assert!(
                    shown[0].ends_with(" true false false"),
                    "{path:?} {shown:?}"
                );
            }
            1
        };
        publish(&mut engine, &red, sequence, "kite");
        expect_text(&mut engine, "total", "kite false false true");
        if page {
            expect_text(&mut engine, "page", "kite false false true");
        }
        press(&mut engine, "close");
        provider.pump(&mut engine);
        assert_eq!(provider.seen(), "-red", "{path:?}");
    }
}

#[test]
fn a_reader_that_returns_waits_for_the_call_that_another_reader_refreshes() {
    // The third reader keeps the stream open while the count refreshes it.
    let source = TWO_READERS
        .replace(
            "  action search",
            "  resource third = observeDeck(deckID=\"birds\", search=\"red\") as shape Sample else empty()\n  action search",
        )
        .replace(
            "      button \"Red\"",
            "      text third.code testId=\"third\"\n      button \"Red\"",
        );
    for path in [
        &["close-list", "open-list", "refresh-count"][..],
        &["close-list", "|", "open-list", "refresh-count"],
        &["refresh-count", "close-list", "open-list"],
    ] {
        let (_, mut engine, _) = boot_with_source(&source);
        let mut provider = Provider::default();
        provider.pump(&mut engine);
        publish(&mut engine, provider.call("red"), 1, "robin");
        provider.seen();
        for button in path {
            if *button == "|" {
                provider.pump(&mut engine);
            } else {
                press(&mut engine, button);
            }
        }
        provider.pump(&mut engine);
        assert_eq!(provider.seen(), "+red -red", "{path:?}");
        expect_text(&mut engine, "page", " true false false");
        expect_text(&mut engine, "total", "robin true false false");
        expect_text(&mut engine, "third", "robin");
        publish(&mut engine, provider.call("red"), 1, "kite");
        expect_text(&mut engine, "page", "kite false false true");
        expect_text(&mut engine, "total", "kite false false true");
        expect_text(&mut engine, "third", "kite");
    }
}

#[test]
fn a_shared_call_ends_for_every_reader_and_a_refresh_opens_the_next() {
    let end = Reply::Called(Ok(sample("robin").to_bytes()));
    for (reply, state) in [
        (unavailable(), "robin false true false"),
        (end, "robin false false true"),
    ] {
        let (_, mut engine, _) = boot_with_source(TWO_READERS);
        let mut provider = Provider::default();
        provider.pump(&mut engine);
        let first = provider.call("red").clone();
        publish(&mut engine, &first, 1, "robin");
        assert_eq!(engine.deliver(&first, reply), Verdict::Accepted);
        expect_text(&mut engine, "page", state);
        expect_text(&mut engine, "total", state);
        assert_eq!(engine.deliver(&first, unavailable()), Verdict::Consumed);
        provider.running.clear();
        provider.pump(&mut engine);
        assert_eq!(provider.seen(), "+red");

        press(&mut engine, "refresh");
        provider.pump(&mut engine);
        assert_eq!(provider.seen(), "+red");
        publish(&mut engine, provider.call("red"), 1, "kite");
        expect_text(&mut engine, "page", "kite false false true");
        expect_text(&mut engine, "total", state);
    }
}

/// A browser shows the same readings: `web/tests/local-read-browser.test.mjs`.
#[test]
fn a_refresh_and_a_failure_leave_a_stream_without_a_current_value() {
    let (_, mut engine, _) = boot_with_source(TWO_READERS);
    let mut provider = Provider::default();
    provider.pump(&mut engine);
    let shows = |engine: &mut CoreEngine, page: &str, total: &str| {
        expect_text(engine, "page", page);
        expect_text(engine, "total", total);
    };
    let lose = |engine: &mut CoreEngine, provider: &mut Provider| {
        let verdict = engine.deliver(provider.call("red"), unavailable());
        assert_eq!(verdict, Verdict::Accepted);
        provider.running.clear();
    };
    shows(&mut engine, " true false false", " true false false");
    publish(&mut engine, provider.call("red"), 1, "a");
    shows(&mut engine, "a false false true", "a false false true");
    press(&mut engine, "refresh");
    provider.pump(&mut engine);
    shows(&mut engine, "a true false false", "a false false true");
    publish(&mut engine, provider.call("red"), 1, "b");
    shows(&mut engine, "b false false true", "b false false true");
    lose(&mut engine, &mut provider);
    shows(&mut engine, "b false true false", "b false true false");
    press(&mut engine, "refresh");
    provider.pump(&mut engine);
    shows(&mut engine, "b true false false", "b false true false");
    publish(&mut engine, provider.call("red"), 1, "c");
    shows(&mut engine, "c false false true", "b false true false");
    // A call that fails before it answers leaves the last value, which is not current.
    press(&mut engine, "refresh");
    provider.pump(&mut engine);
    lose(&mut engine, &mut provider);
    shows(&mut engine, "c false true false", "b false true false");
}

/// A browser does the same: `a list and its count share one observation`.
#[test]
fn a_refresh_closes_a_stream_that_waits_for_a_current_value_until_the_next() {
    let source = TWO_READERS.replace(
        "  action search(",
        "  resource detail = observeDeck(deckID=\"birds\", search=\"jay\") when current(page) as shape Sample else empty()\n  action search(",
    );
    let (_, mut engine, _) = boot_with_source(&source);
    let mut provider = Provider::default();
    provider.pump(&mut engine);
    publish(&mut engine, provider.call("red"), 1, "robin");
    provider.pump(&mut engine);
    assert_eq!(provider.seen(), "+red +jay");
    press(&mut engine, "refresh");
    provider.pump(&mut engine);
    assert_eq!(provider.seen(), "+red -red -jay");
    publish(&mut engine, provider.call("red"), 1, "kite");
    provider.pump(&mut engine);
    assert_eq!(provider.seen(), "+jay");
}

#[test]
fn a_reader_that_cannot_take_a_value_fails_alone() {
    let (_, mut engine, _) = boot_with_source(
        r#"use observeDeck, Sample from "local/meter"
component App:
  state counted = true
  resource page = observeDeck(deckID="birds", search="red") as shape Sample
  resource total = observeDeck(deckID="birds", search="red") when counted as shape Sample else empty()
  derive share = current(total) ? 1 / total.code.length : 1
  action count(on: bool):
    counted = on
  view:
    column:
      text `${page.code} ${failed(page)}` testId="page"
      text `${total.code} ${failed(total)}` testId="total"
      button "Open count" press=count(true) testId="open-count"
      button "Close count" press=count(false) testId="close-count"
"#,
    );
    let red = engine.released_calls().remove(0).capability;
    publish(&mut engine, &red, 1, "robin");
    expect_text(&mut engine, "total", "robin false");
    // A derive that is not finite refuses the value it comes from.
    publish(&mut engine, &red, 2, "");
    expect_text(&mut engine, "page", " false");
    expect_text(&mut engine, "total", "robin true");
    publish(&mut engine, &red, 3, "kite");
    expect_text(&mut engine, "page", "kite false");
    expect_text(&mut engine, "total", "robin true");
    // It joins the running call again and takes a value that it accepts or refuses.
    for (sequence, code, total) in [(4, "", " true"), (5, "wren", "wren false")] {
        publish(&mut engine, &red, sequence, code);
        for id in ["close-count", "open-count"] {
            press(&mut engine, id);
            assert!(engine.released_calls().is_empty());
        }
        expect_text(&mut engine, "page", &format!("{code} false"));
        expect_text(&mut engine, "total", total);
    }
}

#[test]
fn each_reader_of_a_bounded_stream_has_a_call_of_its_own() {
    let source = r#"use tally from "local/meter"
component App:
  resource first = tally(poll="lunch") as shape number else empty()
  resource second = tally(poll="lunch") as shape number else empty()
  view:
    text `${first} ${second}` testId="tally"
"#;
    let (_, mut engine, _) = boot_with_source(source);
    let calls = engine.released_calls();
    assert_eq!(calls.len(), 2);
    let opening = engine.publish_module_value(&calls[0].capability, 1, Value::Number(5.));
    assert_eq!(opening, Verdict::Accepted);
    expect_text(&mut engine, "tally", "5 0");
}

#[test]
fn a_question_that_compares_two_readers_never_sees_one_value_without_the_other() {
    for detail in [
        r#"search="jay") when current(page) && current(total) && page.code == total.code as shape Sample else empty()"#,
        r#"search=page.code == total.code ? "jay" : "crow") as shape Sample"#,
    ] {
        let source = TWO_READERS.replace(
            "  action search(",
            &format!(
                r#"  state spared = true
  resource spare = observeDeck(deckID="birds", search="red") when spared as shape Sample else empty()
  resource detail = observeDeck(deckID="birds", {detail}
  action drop:
    spared = false
  action search("#
            ),
        );
        let source = source.replace(
            "      button \"Close\"",
            "      button \"Drop\" press=drop testId=\"drop\"\n      button \"Close\"",
        );
        let (_, mut engine, _) = boot_with_source(&source);
        let mut provider = Provider::default();
        provider.pump(&mut engine);
        let red = provider.call("red").clone();
        publish(&mut engine, &red, 1, "robin");
        provider.pump(&mut engine);
        let jay = provider.call("jay").clone();
        provider.seen();
        for (sequence, code) in [(2, "kite"), (3, "wren")] {
            if sequence == 3 {
                // One reader has left, and the host has not taken its calls since.
                press(&mut engine, "drop");
            }
            publish(&mut engine, &red, sequence, code);
            expect_text(&mut engine, "page", &format!("{code} false false true"));
            expect_text(&mut engine, "total", &format!("{code} false false true"));
            provider.pump(&mut engine);
            assert_eq!(provider.seen(), "", "{detail}");
        }
        publish(&mut engine, &jay, 1, "blue");
    }
}

#[test]
fn streams_joined_together_land_in_the_order_in_which_their_readers_asked() {
    let (_, mut engine, _) = boot_with_source(
        r#"use observeDeck, Sample from "local/meter"
component App:
  state listed = false
  resource red = observeDeck(deckID="birds", search="red") as shape Sample
  resource blue = observeDeck(deckID="birds", search="blue") as shape Sample
  resource second = observeDeck(deckID="birds", search="blue") when listed as shape Sample else empty()
  resource first = observeDeck(deckID="birds", search="red") when listed as shape Sample else empty()
  resource detail = observeDeck(deckID="birds", search="jay") when !current(first) || current(second) as shape Sample else empty()
  action open:
    listed = true
  view:
    column:
      text `${red.code} ${blue.code}`
      text `${first.code} ${second.code}` testId="opened"
      text detail.code
      button "Open" press=open testId="open"
"#,
    );
    let mut provider = Provider::default();
    provider.pump(&mut engine);
    publish(&mut engine, provider.call("red"), 1, "robin");
    publish(&mut engine, provider.call("blue"), 1, "jay");
    provider.seen();
    press(&mut engine, "open");
    provider.pump(&mut engine);
    expect_text(&mut engine, "opened", "robin jay");
    assert_eq!(provider.seen(), "");
}

#[test]
fn readers_that_join_a_running_call_together_take_its_value_in_one_turn() {
    let source = TWO_READERS.replace(
        "  action search(",
        r#"  resource kept = observeDeck(deckID="birds", search="red") as shape Sample
  resource detail = observeDeck(deckID="birds", search="jay") when page.code == total.code as shape Sample else empty()
  action open:
    listed = true
    counted = true
  action search("#,
    );
    let source = source.replace(
        "      button \"Close\"",
        "      button \"Open\" press=open testId=\"open\"\n      button \"Close\"",
    );
    let (_, mut engine, _) = boot_with_source(&source);
    let mut provider = Provider::default();
    provider.pump(&mut engine);
    publish(&mut engine, provider.call("red"), 1, "robin");
    press(&mut engine, "close");
    provider.pump(&mut engine);
    provider.seen();
    press(&mut engine, "open");
    provider.pump(&mut engine);
    expect_text(&mut engine, "page", "robin false false true");
    expect_text(&mut engine, "total", "robin false false true");
    assert_eq!(provider.seen(), "");
}

#[test]
fn a_value_can_close_the_gate_of_another_reader() {
    let page = r#"  resource page = observeDeck(deckID="birds", search="red") as shape Sample
"#;
    let total = r#"  resource total = observeDeck(deckID="birds", search="red") when page.code != "stop" as shape Sample else empty()
"#;
    for resources in [[page, total], [total, page]] {
        let source = format!(
            r#"use observeDeck, Sample from "local/meter"
component App:
{}  view:
    column:
      text page.code testId="page"
      text `${{total.code}} ${{failed(total)}} ${{current(total)}}` testId="total"
"#,
            resources.concat()
        );
        let (_, mut engine, _) = boot_with_source(&source);
        let mut provider = Provider::default();
        provider.pump(&mut engine);
        let red = provider.call("red").clone();
        for (sequence, code, total) in [
            (1, "robin", "robin false true"),
            (2, "stop", " false false"),
            (3, "kite", "kite false true"),
        ] {
            publish(&mut engine, &red, sequence, code);
            provider.pump(&mut engine);
            expect_text(&mut engine, "page", code);
            expect_text(&mut engine, "total", total);
        }
        assert_eq!(provider.seen(), "+red");
    }
}
