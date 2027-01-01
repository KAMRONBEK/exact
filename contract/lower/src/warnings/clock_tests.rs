use super::*;
use contract_syntax::Span;

#[test]
fn clock_warnings_need_room_at_their_own_priority() {
    let file = contract_syntax::parse(
        "type Ack = {\n  ok: bool,\n}\ncomponent App\n  mutation wrote as shape Ack\n  action save\n    send wrote = keep(performanceNow())\n  view\n    button \"Save\" press=save\n",
    ).unwrap();
    for (prior, count, expected) in [
        ("lower-count-plural", MAX_WARNINGS - 1, true),
        ("lower-count-plural", MAX_WARNINGS, false),
        ("lower-symbol-alias", MAX_WARNINGS, true),
    ] {
        let mut warnings: Vec<_> = (0..count)
            .map(|i| LowerError {
                id: prior,
                message: i.to_string(),
                span: Span::default(),
            })
            .collect();
        performance_now(
            &file.components[0],
            &file,
            &Repeats::default(),
            &mut warnings,
        );
        assert_eq!(
            warnings
                .iter()
                .any(|w| w.id == "type-performance-now-persisted"),
            expected,
            "{prior} x {count}"
        );
    }
}
