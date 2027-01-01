use super::*;

#[test]
fn a_file_address_starts_at_the_folder_of_the_module() {
    let written = |js: &str| {
        let out = beside_module(js.into()).unwrap();
        let (_, code) = out.split_once("})();\n").unwrap();
        code.to_owned()
    };
    assert_eq!(
        written(r#"f("/{beside}/a.png",'<img src="/{beside}/b.png">','/{beside}/')"#),
        r#"f((__BESIDE+"a.png"),('<img src="'+__BESIDE+'b.png">'),(__BESIDE))"#
    );
    assert_eq!(
        written("`${x}/{beside}/a.png`+`/{beside}/b.png`"),
        "`${x}${__BESIDE}a.png`+`${__BESIDE}b.png`"
    );
    // Text that only looks like a file of the app stays.
    let plain = r#"f("/assets/a.png","https://cdn.example/assets/a.png")"#;
    assert_eq!(beside_module(plain.into()).unwrap(), plain);
    assert!(beside_module("f(/{beside}/)".into()).is_err());
}

#[test]
fn the_facts_of_a_window_are_those_of_the_host() {
    for (written, read) in [
        (
            "scrollTo(scrollX,scrollY+innerHeight)",
            "window.scrollTo(window.scrollX,window.scrollY+window.innerHeight)",
        ),
        (
            "dispatchEvent(new Event('exact-page'))",
            "window.dispatchEvent(new window.Event('exact-page'))",
        ),
        (
            "new Comment;new CompositionEvent(t);new PointerEvent(t)",
            "new window.Comment;new window.CompositionEvent(t);new window.PointerEvent(t)",
        ),
        (
            "new ErrorEvent(t);new MessageEvent(t)",
            "new window.ErrorEvent(t);new window.MessageEvent(t)",
        ),
        (
            "f(a.constructor===Animation)",
            "f(a.constructor===window.Animation)",
        ),
        (
            "getComputedStyle(node);globalThis.getComputedStyle?.(node)",
            "window.getComputedStyle(node);window.getComputedStyle?.(node)",
        ),
        (
            "cancelAnimationFrame(requestAnimationFrame(run))",
            "window.cancelAnimationFrame(window.requestAnimationFrame(run))",
        ),
        (
            "f(requestAnimationFrame)",
            "f(window.requestAnimationFrame.bind(window))",
        ),
        (
            "node instanceof Element&&root instanceof ShadowRoot",
            "node instanceof window.Element&&root instanceof window.ShadowRoot",
        ),
        (
            "new MutationObserver(a);new ResizeObserver(b);new IntersectionObserver(c)",
            "new window.MutationObserver(a);new window.ResizeObserver(b);new window.IntersectionObserver(c)",
        ),
        (
            "addEventListener('pagehide',f);globalThis.addEventListener('hashchange',g)",
            "window.addEventListener('pagehide',f);globalThis.addEventListener('hashchange',g)",
        ),
        (
            "removeEventListener('resize',settle)",
            "window.removeEventListener('resize',settle)",
        ),
        (
            "matchMedia(q);globalThis.matchMedia(q)",
            "window.matchMedia(q);globalThis.matchMedia(q)",
        ),
        ("f({innerWidth})", "f({innerWidth:window.innerWidth})"),
        (
            "globalThis.visualViewport??globalThis.setTimeout",
            "window.visualViewport??globalThis.setTimeout",
        ),
        // A receiver, a longer name, a key, a text and a name that the code declares stay.
        ("node.scrollTo(a.scrollX)", "node.scrollTo(a.scrollX)"),
        (
            "f(innerWidthPx,'innerWidth')",
            "f(innerWidthPx,'innerWidth')",
        ),
        (
            "{const scrollX=1,o={scrollY:scrollX};f(o,scrollX)}",
            "{const scrollX=1,o={scrollY:scrollX};f(o,scrollX)}",
        ),
    ] {
        assert_eq!(of_host_window(written).unwrap(), read);
    }
}

#[test]
fn drawings_stand_beside_an_embedded_module() {
    let compiled = contract::compile("component App:\n  view:\n    text \"A\"\n").unwrap();
    let mut plan = Plan::new(&compiled);
    for (embedded, folder) in [(false, "/"), (true, BESIDE)] {
        plan.facts.route_options.embedded = embedded;
        let drawings = crate::drawing::runtime(&plan);
        assert!(drawings.starts_with(&format!("const drawURL=\"{folder}")));
    }
}
