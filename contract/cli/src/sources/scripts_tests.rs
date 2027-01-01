use super::read_script;
use crate::CompileSession;
use exact_filesystem::Stamp;
use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

/// A later time, at which a file that a test has just written counts as settled.
fn later() -> SystemTime {
    SystemTime::now() + Duration::from_secs(60)
}

struct App {
    dir: tempfile::TempDir,
    session: CompileSession,
}

impl App {
    fn new(files: &[(&str, &str)]) -> Self {
        let app = Self {
            dir: tempfile::tempdir().unwrap(),
            session: CompileSession::new(),
        };
        app.write(
            "app.contract",
            "type Row = { id: number }\ncomponent App\n  resource list = rows() as shape Row[]\n  view\n    column\n      for r in list key=r.id\n        text `${r.id}`\n",
        );
        for (name, text) in files {
            app.write(name, text);
        }
        app
    }

    /// An app whose files count as settled at once.
    fn settled(files: &[(&str, &str)]) -> Self {
        let mut app = Self::new(files);
        app.session.cache.scripts.now = later;
        app
    }

    fn write(&self, name: &str, text: &str) {
        fs::write(self.dir.path().join(name), text).unwrap();
    }

    /// Compile for `target`. Returns the refusals, which a new session must share, and how many
    /// files were read and parsed.
    fn compile(&mut self, target: &str) -> (Vec<String>, [u64; 2]) {
        fn refusals(session: &mut CompileSession, entry: &Path, target: &str) -> Vec<String> {
            let compiled = session.compile_path_ported_for_target(entry, target);
            let errors = compiled.err().unwrap_or_default();
            let text = |e: &crate::CompileError| format!("{} {:?} {:?}", e.id, e.file, e.span);
            errors.iter().map(text).collect()
        }
        let entry = self.dir.path().join("app.contract");
        self.session.reset_cache_stats();
        let found = refusals(&mut self.session, &entry, target);
        let fresh = refusals(&mut CompileSession::new(), &entry, target);
        assert_eq!(found, fresh);
        let stats = self.session.cache_stats();
        (found, [stats.script_reads, stats.script_parses])
    }
}

const ROWS: &str = "export const rows = () => [{ id: 1 }];\n";
const SECRETS: &str = "import { read } from \"exact:secrets\";\nexport const get = read;\n";

#[test]
fn a_save_reads_and_parses_one_of_three_hundred_files() {
    let mut app = App::settled(&[]);
    let mut entry = String::from(ROWS);
    for i in 0..300 {
        entry += &format!("import {{ v{i} }} from \"./m{i}\";\n");
        app.write(&format!("m{i}.ts"), &format!("export const v{i} = {i};\n"));
    }
    app.write("app.ts", &entry);
    assert_eq!(app.compile("web"), (vec![], [301, 301]));
    assert_eq!(app.compile("web"), (vec![], [0, 0]));
    app.write("m7.ts", "export const v7 = 'seven';\n");
    assert_eq!(app.compile("web"), (vec![], [1, 1]));
    // The same contents again, as a formatter or a generator writes them.
    fs::rename(app.dir.path().join("m7.ts"), app.dir.path().join("old")).unwrap();
    app.write("m7.ts", "export const v7 = 'seven';\n");
    assert_eq!(app.compile("web"), (vec![], [1, 0]));
}

#[test]
fn other_contents_with_the_same_size_and_time_are_read() {
    let entry = format!("import \"./kept\";\n{ROWS}");
    let harmless = SECRETS.replace("exact:secrets", "exact:sekrets");
    let mut app = App::settled(&[("app.ts", &entry), ("kept.ts", &harmless)]);
    let path = app.dir.path().join("kept.ts");
    let written = fs::metadata(&path).unwrap().modified().unwrap();
    assert_eq!(app.compile("web").0, [""; 0]);
    // The clock of a file system moves in steps, so one write can come too soon.
    let stamp = || Stamp::settled(&path, later()).unwrap();
    let before = stamp();
    let moved = (0..10_000).any(|_| {
        fs::write(&path, SECRETS).unwrap();
        let file = fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(written).unwrap();
        stamp() != before
    });
    assert!(moved);
    let (refused, work) = app.compile("web");
    assert!(refused[0].contains("kept.ts"), "{refused:?}");
    assert_eq!(work, [1, 1]);
}

/// A folder that comes back holds the files with the times and the identities they had.
#[test]
fn a_file_replaced_while_it_was_read_is_read_again() {
    let mut app = App::settled(&[("app.ts", &format!("import \"./lib/kept\";\n{ROWS}"))]);
    for (folder, text) in [("lib", ROWS), ("other", SECRETS)] {
        fs::create_dir(app.dir.path().join(folder)).unwrap();
        app.write(&format!("{folder}/kept.ts"), text);
    }
    app.session.cache.scripts.read = |file| {
        let lib = file.parent().unwrap();
        let other = lib.with_file_name("other");
        if lib.ends_with("lib") && other.exists() {
            fs::rename(lib, lib.with_file_name("first"))?;
            fs::rename(other, lib)?;
        }
        fs::read_to_string(file)
    };
    assert_eq!(app.compile("web").0.len(), 1);
    let at = |name| app.dir.path().join(name);
    fs::rename(at("lib"), at("second")).unwrap();
    fs::rename(at("first"), at("lib")).unwrap();
    assert_eq!(app.compile("web").0, [""; 0]);
}

#[test]
fn a_removed_import_and_a_removed_file_reach_nothing() {
    let entry = format!("import \"./kept\";\n{ROWS}");
    let mut app = App::settled(&[("app.ts", &entry), ("kept.ts", SECRETS)]);
    assert_eq!(app.compile("web").0.len(), 1);
    app.write("app.ts", ROWS);
    assert_eq!(app.compile("web"), (vec![], [1, 1]));
    app.write("app.ts", &entry);
    assert_eq!(app.compile("web").0.len(), 1);
    fs::remove_file(app.dir.path().join("kept.ts")).unwrap();
    assert_eq!(app.compile("web"), (vec![], [0, 0]));
    // Another file takes the name that the import resolves to.
    app.write("kept.js", SECRETS);
    assert_eq!(app.compile("web").0.len(), 1);
}

#[test]
fn a_file_written_a_moment_ago_is_read_again_but_not_parsed() {
    let mut app = App::new(&[("app.ts", ROWS)]);
    assert_eq!(app.compile("web").1, [1, 1]);
    assert_eq!(app.compile("web").1, [1, 0]);
}

#[test]
fn what_a_file_says_serves_each_target() {
    let entry = format!(
        "import {{ read }} from \"exact:secrets\";\nexport const grants = \"secret.keep a.b\";\nexport const get = () => read(\"a.b\");\n{ROWS}"
    );
    let mut app = App::settled(&[("app.ts", &entry)]);
    assert_eq!(app.compile("ios"), (vec![], [1, 1]));
    let (refused, work) = app.compile("web");
    assert_eq!((refused.len(), work), (1, [0, 0]), "{refused:?}");
    assert_eq!(app.compile("ios"), (vec![], [0, 0]));
}

fn specifiers(code: &str) -> Vec<String> {
    let script = read_script(Path::new("app.ts"), code.into());
    let imports = script.imports.into_iter();
    imports.map(|(spec, _, _)| spec).collect()
}

#[test]
fn imports_are_read_as_the_bake_reads_them() {
    let code = "import { a } from '@exact/notifications';\n\
         import type { B } from '@exact/clipboard';\n\
         import { type C } from \"zod/v4\";\n\
         export * from './local.js';\n\
         export type { D } from 'types-only';\n\
         import './side';\n\
         const later = await import(\"lazy-pkg\");\n\
         // import { d } from 'commented';\n\
         /* import { e } from 'blocked'; */\n\
         const url = 'https://example.com'; import x from 'after-url';\n\
         import type from 'named-type';\n\
         import { \"a-b\" as ab } from 'string-name';\n\
         const meta = import.meta.url;\n";
    assert_eq!(
        specifiers(code),
        [
            "@exact/notifications",
            "./local.js",
            "./side",
            "lazy-pkg",
            "after-url",
            "named-type",
            "string-name"
        ]
    );
}

/// A string, template or regular expression is no code: what it holds
/// neither imports nor hides an import (ECMA-262 §12).
#[test]
fn a_string_or_a_comment_neither_adds_nor_drops_an_import() {
    let read = specifiers;
    assert_eq!(
        read(
            "const note = \"/*\";\nimport { rows } from \"@exact/ledger\";\nconst end = \"*/\";\n"
        ),
        ["@exact/ledger"]
    );
    assert_eq!(
        read("const hint = 'import { takePhoto } from \"@exact/camera\"';\nconst u = \"a//b\"; import { x } from \"@exact/real\";\n"),
        ["@exact/real"]
    );
    assert_eq!(
        read("const t = `import \"tpl\" ${await import('inside')} ${{ a: 1 }.a}`;\nimport y from 'after-template';\n"),
        ["inside", "after-template"]
    );
    assert_eq!(
        read("const r = /import \"rx\"|'/g; const q = a / b / c;\nimport z from 'after-regex';\n"),
        ["after-regex"]
    );
    assert_eq!(
        read("// a plain list, not the exact-camera view\n"),
        Vec::<String>::new()
    );
    assert_eq!(
        read("const s = \"\\\r\nimport { open } from '@exact/hid'\";\n"),
        Vec::<String>::new()
    );
    assert_eq!(
        read("\u{feff}// notes\u{2028}import\u{a0}{ open } from \"@exact/hid\";\n"),
        ["@exact/hid"]
    );
}
