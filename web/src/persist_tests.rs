//! Where the page keeps the value of a persisted state.
use crate::regressions_tests::fixture;

/// The key prefix of the persisted states on the page that `source` publishes.
fn prefix(source: &str) -> String {
    let (_temp, request) = fixture(source);
    let site = crate::prepare(&request).unwrap();
    let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
    let (_, rest) = html.split_once("PERSIST_PRE=").unwrap();
    rest.split_once(',').unwrap().0.to_owned()
}

#[test]
fn a_publication_reads_what_the_one_before_it_kept() {
    let before = r#"component App:
  state token = "" persist
  action sign:
    token = "t"
  view:
    button "Sign in" press=sign
"#;
    let after = before.replace("Sign in", "Continue");
    for source in [before, &after] {
        assert_eq!(prefix(source), r#""exact:persist:v1:dev.exact.test:""#);
    }
}
