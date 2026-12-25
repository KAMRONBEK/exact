use super::*;

/// After two 300-point offset changes, require a pan and a visible change beyond 600.
pub(super) fn check(host: &mut Ios) {
    let start = |id: &str| Record::StartFrames {
        span: "pager".into(),
        scroll: Some(id.into()),
    };
    let stop = Record::StopFrames("pager".into());
    assert!(host.send(start("missing")).result.is_err());
    let editor = host.send(start("notes"));
    let path = host.exchange(&Record::Drag {
        test_id: "notes".into(),
        by: 24.,
        duration_ms: 100,
    });
    for reply in [editor.result, path] {
        assert!(reply.unwrap_err().message.contains("scroll view"));
    }
    let hidden = host.send(start("hidden"));
    assert!(hidden.result.unwrap_err().message.contains("visible"));
    assert!(matches!(
        host.send(start("s")).result,
        Ok(Answered::Recording)
    ));
    assert!(host.send(start("s")).result.is_err());
    assert!(host
        .send(Record::StopFrames("other".into()))
        .result
        .is_err());

    let drag = |by| Record::Drag {
        test_id: "s".into(),
        by,
        duration_ms: 300,
    };
    assert!(host.send(drag(2000.)).result.is_err());
    // Ask for a valid path, then finish without sending a touch.
    assert!(matches!(
        host.exchange(&drag(120.)),
        Ok(Answered::DragPath { .. })
    ));
    let missed = host.exchange(&Record::FinishDrag).unwrap_err();
    assert!(
        missed.message.contains("did not finish a pan"),
        "{missed:?}"
    );
    let drag = host.send(drag(120.));
    assert!(
        matches!(
            drag.result,
            Ok(Answered::Scrolled { position, through: exact_session_host::Through::Platform })
                if position.offset > 600.
        ),
        "{drag:?}"
    );
    let Answered::Frames(span) = host.send(stop.clone()).result.unwrap() else {
        panic!("expected display times")
    };
    assert!(host.send(stop).result.is_err());
    assert_eq!(span.scroll.as_deref(), Some("s"));
    assert!(span.samples.iter().any(|f| f.dragging));
    assert!(span
        .samples
        .iter()
        .any(|f| f.offset.is_some_and(|x| x > 600.)));
    assert!(span
        .samples
        .windows(2)
        .all(|pair| pair[1].timestamp_ms > pair[0].timestamp_ms));
    assert!(span.samples.iter().all(|f| f.target_ms > f.timestamp_ms));
    assert!(
        span.samples.windows(2).any(|pair| {
            !pair[0].dragging && !pair[0].decelerating && pair[0].offset == pair[1].offset
        }),
        "idle display intervals are missing"
    );
}
