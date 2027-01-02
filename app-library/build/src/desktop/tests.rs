use super::*;

// Two object files make the C helper eligible for archive selection.
// The C++ copies can also be silently coalesced by their equal inline name.
#[test]
#[cfg(unix)]
fn desktop_modules_isolate_equal_c_and_cpp_names() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path();
    let target = crate::host_target();
    let mut failed = vec![];
    for cpp in [false, true] {
        let cc = if cpp { "c++" } else { "cc" };
        let mut objects = Vec::new();
        for (entry, n) in [("deck", 31), ("hand", 42)] {
            let source = if cpp {
                format!("struct App {{ int deal() {{ return {n}; }} }};\nextern \"C\" int {entry}() {{ return App().deal(); }}")
            } else {
                format!("int cards(void); int {entry}(void) {{ return cards(); }}")
            };
            let mut inputs = vec![("entry", source)];
            if !cpp {
                inputs.push(("util", format!("int cards(void) {{ return {n}; }}")));
            }
            let archive = work.join(format!("{entry}-{cpp}.a"));
            let mut ar = Command::new("ar");
            ar.arg("rcs").arg(&archive);
            for (stem, text) in inputs {
                let path = work
                    .join(stem)
                    .with_extension(if cpp { "cpp" } else { "c" });
                let object = path.with_extension("o");
                fs::write(&path, text).unwrap();
                let mut compile = Command::new(cc);
                compile
                    .args(["-O0", "-fPIC", "-c"])
                    .arg(&path)
                    .arg("-o")
                    .arg(&object);
                run(compile, "compile provider").unwrap();
                ar.arg(object);
            }
            run(ar, "archive provider").unwrap();
            objects.push(isolate_archive(work, &target, &archive, entry).unwrap());
        }
        let main = work.join("main.c");
        fs::write(
            &main,
            "int deck(void), hand(void); int main(void) { return deck()!=31 || hand()!=42; }",
        )
        .unwrap();
        let exe = work.join("test");
        let mut link = Command::new("cc");
        link.arg(main).args(objects).arg("-o").arg(&exe);
        run(link, "link both providers").unwrap();
        if !Command::new(exe).status().unwrap().success() {
            failed.push(cc);
        }
    }
    assert!(failed.is_empty(), "crossed calls in {failed:?}");
}
