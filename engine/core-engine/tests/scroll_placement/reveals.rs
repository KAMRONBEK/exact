//! Which rows stand when a reveal moves the clip (LLP 1172.002.001).
use super::*;

#[test]
fn an_instant_reveal_mounts_the_rows_it_will_show() {
    let mut lab = Lab::long("");
    let mounted = |lab: &mut Lab, row: usize| lab.mounted(&format!("item-{row}"));
    let last = (0..200).take_while(|row| mounted(&mut lab, *row)).count() - 1;
    for (options, covered) in [
        (r#"block="start""#, true),
        // An explicit offset counts from the row's top.
        (r#"block="end", offset=0"#, true),
        (r#"block="start", behavior="smooth""#, false),
    ] {
        let app = source("", 200).replace(
            r#"scrollIntoView("feed", 0, block="start")"#,
            &format!(r#"scrollIntoView("feed", {last}, {options})"#),
        );
        let mut lab = Lab::from_source(&app, Some(0.));
        lab.press("jump");
        assert_eq!(mounted(&mut lab, last + 4), covered, "{options}");
    }
}
