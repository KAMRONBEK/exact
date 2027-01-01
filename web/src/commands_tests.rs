use super::*;

#[test]
fn only_pages_that_restore_a_row_ship_the_offset_calculation() {
    for arg in ["", ", offset=0", ", offset=within"] {
        let source = format!(
            r#"component App:
  action jump(within: number):
    scrollIntoView("rows", 70{arg})
  view:
    column:
      button "Jump" press=jump(7)
      list id="rows" virtualized=true height=200:
        for i in range(100) key=i:
          text i.toString() height=40
"#
        );
        let code = crate::expr_tests::build(&source).unwrap();
        assert_eq!(
            code.contains("offsetAt(at)+offset"),
            !arg.is_empty(),
            "{arg}"
        );
    }
}

#[test]
fn reveals_ship_only_the_scroll_padding_the_page_can_use() {
    for (padding, percent, math) in [
        ("", false, false),
        ("scroll-padding-top=20", false, false),
        ("scroll-padding-top=(size / 5)", false, false),
        ("scroll-padding-top=`calc(100% / ${size})`", true, false),
        ("scroll-padding-top=`calc(10% + ${size}px)`", true, true),
        ("scroll-padding-top=pad", true, true),
        (
            r#"scroll-padding-top=(size > 0 ? "10%" : "20%")"#,
            true,
            false,
        ),
        (r#"scroll-padding-top="10%""#, true, false),
        (
            r#"scroll-padding-top=(size > 0 ? some("10%") : none)"#,
            true,
            false,
        ),
        (r#"scroll-padding-top="calc(10% + 2px)""#, true, true),
    ] {
        let source = format!(
            r#"component App:
  state result = ""
  state size = 100
  derive pad = size > 0 ? some("10%") : some("calc(10% + 4px)")
  action done(status: string):
    result = status
    size = 0
  action jump:
    scrollIntoView("rows", 70, then=done)
  view:
    column:
      button "Jump" press=jump
      text result
      scroll height=100 scroll-padding-top="calc(10% + 5px)":
        view height=300
      list id="rows" virtualized=true height=200 {padding}:
        for i in range(100) key=i:
          text i.toString() height=40
"#
        );
        let code = crate::expr_tests::build(&source).unwrap();
        assert!(code.contains("seekByKey"));
        assert_eq!(code.contains("revealPercent"), percent, "{padding}");
        assert_eq!(code.contains("revealStyle"), math, "{padding}");
    }
}

const REVEAL_MARK: &str = r#"component App:
  state size = 10
  action change:
    size = 5
    scrollIntoView("mark", then=done)
  action done(status: string):
    size = 2
  view:
    scroll height=300 PADDING:
      button "Change" press=change
      view id="mark" height=300
"#;

#[test]
fn probing_scroll_padding_selects_no_expression_helpers() {
    for (padding, math) in [
        (
            r#"(range(min(size, 20)).length > 5 ? "10%" : "20%")"#,
            false,
        ),
        ("`calc(10% + ${size}px)`", true),
    ] {
        let source = REVEAL_MARK.replace("PADDING", &format!("scroll-padding-top={padding}"));
        let compiled = contract::compile(&source).unwrap();
        let plan = Plan::new(&compiled);
        assert_eq!(reveal_padding(&plan), (true, math));
        assert!(!crate::expr::Helper::Range.needed(&plan));
    }
}

#[test]
fn arrival_checks_read_scroll_padding_from_the_page_head() {
    use std::fs;
    let source = REVEAL_MARK.replace(" PADDING", "");
    for (inline, linked, needed) in [
        (
            "html{width:100%}",
            "html{scroll-padding-top:12px;width:100%}",
            false,
        ),
        ("html{scroll-padding-top:10%}", "", true),
        ("", "html{scroll-padding-top:var(--pad)}", true),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path();
        let manifest = serde_json::json!({
            "app":{"id":"org.example.list","name":"List"},
            "host":{"web":{"head":[{"style":{"text":inline}},
                {"link":{"rel":"stylesheet","href":"assets/site.css"}}]}}
        });
        fs::write(app.join("app.json"), manifest.to_string()).unwrap();
        fs::write(app.join("app.contract"), &source).unwrap();
        fs::create_dir(app.join("assets")).unwrap();
        fs::write(app.join("assets/site.css"), linked).unwrap();
        let mut session = crate::DevSession::default();
        for out in ["first", "cached"] {
            let options = crate::tests::options(app, &app.join(out));
            let result = crate::build_dev(&options, &mut session);
            assert_eq!(result.exit_code, 0, "{:?}", result.findings);
            let page = fs::read_to_string(options.out.join("index.html")).unwrap();
            assert_eq!(
                page.contains("revealPercent"),
                needed,
                "{out} {inline} {linked}"
            );
        }
    }
}

#[test]
fn seeded_module_commands_need_one_turn_and_keep_the_retry_argument() {
    let turn = "function turn(body,retry){return retry;}";
    assert_eq!(
        module_turn(turn).unwrap(),
        "function commitBrowserTurn(body,retry){return retry;}"
    );
    assert!(module_turn("").is_err());
    assert!(module_turn(&turn.repeat(2)).is_err());
}

#[test]
fn seeded_dialog_command_hooks_refuse_missing_and_duplicate_anchors() {
    let plan=contract::compile("component App\n  action reveal\n    showModal(\"confirm\")\n  view\n    button press=reveal\n      text \"Reveal\"\n").unwrap();
    let plan = crate::plan::Plan::new(&plan);
    let runtime = include_str!("mutation.js");
    let template = turn_template(&plan, runtime, true).unwrap();
    let wired = wire(&plan, template, false, true, false, Default::default()).unwrap();
    assert!(wired.contains("queueMicrotask(()=>complete(capability,reply))"));
    assert!(wired.contains("queueMicrotask(()=>deliver(capability,reply))"));
    assert!(wired.contains("queueMicrotask(land)"));
    let turn_body = &wired[wired.find("function turn(body)").expect("turn body")..];
    let close_pos = turn_body
        .find("closeDialogs(_d)")
        .expect("closeDialogs hook");
    let put_back_pos = turn_body.find("putBack(saved)").expect("putBack call");
    let restore_pos = turn_body
        .find("restoreDialogs(_df,_po)")
        .expect("restoreDialogs hook");
    let busy_clear_pos = turn_body[restore_pos..]
        .find("dialogBusy=0")
        .map(|o| restore_pos + o)
        .expect("dialogBusy clear after restoreDialogs");
    assert!(
        close_pos < put_back_pos && put_back_pos < restore_pos && restore_pos < busy_clear_pos,
        "closeDialogs must run before DOM rollback and restoreDialogs after DOM rollback before clearing dialogBusy"
    );
    for (from, _) in TRANSACTION {
        for changed in [
            runtime.replace(from, ""),
            runtime.replace(from, &from.repeat(2)),
        ] {
            assert!(turn_template(&plan, &changed, true)
                .unwrap_err()
                .contains(from));
        }
    }
}
#[test]
fn dialog_command_helper_stays_under_its_byte_row() {
    fn compressed(source: &str) -> usize {
        let mut output = Vec::new();
        {
            let mut w = brotli::CompressorWriter::new(&mut output, 4096, 11, 22);
            std::io::Write::write_all(&mut w, source.as_bytes()).unwrap();
        }
        output.len()
    }
    let limits: toml::Value = crate::recorded::ratchets();
    let accepts = |source: &str| {
        source.len() <= limits["browser_commands"]["raw"].as_integer().unwrap() as usize
            && compressed(source)
                <= limits["browser_commands"]["brotli"].as_integer().unwrap() as usize
    };
    // The helper with its popover stack is the largest a page ships.
    let helper = stack(&HELPER, true);
    println!(
        "browser command helper: raw={} Brotli={}",
        helper.len(),
        compressed(&helper)
    );
    assert!(accepts(&helper));
    let seed = format!(
        "{helper}{}",
        "x".repeat(
            limits["browser_commands"]["raw"].as_integer().unwrap() as usize + 1 - helper.len()
        )
    );
    assert!(!accepts(&seed));
}
mod acceptance {
    use crate as exact_static_web;
    include!("../tests/dialog_commands.rs");
    include!("../tests/modal_derive.rs");
}
