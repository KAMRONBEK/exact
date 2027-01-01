//! A refusal names an attribute or a style as the app wrote it.
use contract_lower::{tags::AttrTarget, vocab::attrs};
use exact_linux_api::spelling;
use exact_schema::{PropId, StyleId};

#[test]
fn seeded_each_name_is_one_that_contract_reads() {
    let attrs = attrs();
    let wrong = |name: &str, same: &dyn Fn(&AttrTarget) -> bool| {
        let mut names = attrs.iter().filter(|(_, target)| same(target)).peekable();
        // A row without an attribute of its own has no spelling to check.
        names.peek().is_some() && !names.any(|(written, _)| *written == name)
    };
    for &id in &PropId::ALL {
        let name = spelling::property(id);
        let same = |t: &AttrTarget| matches!(t, AttrTarget::Prop(p) if *p == id);
        assert!(!wrong(&name, &same), "{id:?} is not written {name}");
    }
    for &id in &StyleId::ALL {
        let name = spelling::style(id);
        // A style of a state or a part is written as the plain one, in a block.
        let same = |t: &AttrTarget| matches!(t, AttrTarget::Styles(rows) if *rows == [id]);
        assert!(
            name.contains("` in `:") || !wrong(name.trim_matches('`'), &same),
            "{id:?} is not written {name}"
        );
    }
    assert_eq!(
        spelling::style(StyleId::PressBackgroundColor),
        "`background-color` in `:active`"
    );
}
