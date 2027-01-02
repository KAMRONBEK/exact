//! Cargo variables and dep-info shared by native hosts.
use super::*;
use crate::local::rust::build::{recorded, variables};

#[test]
fn cargo_gets_only_the_variables_that_it_needs() {
    let kept = |windows| {
        let names = [
            "Cargo_Home",
            "http_proxy",
            "LIB",
            "MY_TOKEN",
            "Path",
            "PATH",
            "RUSTUP_TOOLCHAIN",
            "rustup_toolchain",
            "UserProfile",
        ];
        let all = names.map(|name| (name.into(), "".into()));
        variables(all.into_iter(), windows)
            .into_keys()
            .collect::<Vec<_>>()
    };
    assert_eq!(kept(false), ["PATH", "http_proxy"]);
    assert_eq!(
        kept(true),
        ["CARGO_HOME", "HTTP_PROXY", "LIB", "PATH", "USERPROFILE"]
    );
}

#[test]
fn a_build_record_names_each_file_it_read() {
    let record = "/out/lib.a: /app/my\\ module/lib.rs /app/data.json\n\n/app/data.json:\n";
    let files: Vec<_> = recorded(record).collect();
    assert_eq!(
        files,
        ["/app/my module/lib.rs", "/app/data.json"].map(PathBuf::from)
    );
}
