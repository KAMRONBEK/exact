//! Each reader has the parts that its page calls, and one build serves both publishers.
use exact_web_readers as readers;
use std::process::Command;

fn run(command: &mut Command) -> String {
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

/// The page passes `parse` as many arguments as its reader takes. Only a reader with block
/// handles answers the `blocks` command.
#[test]
fn each_reader_has_only_its_own_parts() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("readers");
    std::fs::create_dir_all(&dir).unwrap();
    let mut expected = String::new();
    for (name, bytes, parts) in [
        ("reader", readers::reader(), "parse:0"),
        ("mapped", readers::mapped(), "parse:1"),
        ("links", readers::links(), "parse:1 tables"),
        ("editor", readers::editor(), "edit parse:1 tables"),
        ("moves", readers::moves(), "edit move_block parse:1 tables"),
        (
            "handles",
            readers::handles(),
            "blocks edit move_block parse:1 tables",
        ),
        ("atoms", readers::atoms(), "edit parse:1 tables tokens"),
        (
            "atom_moves",
            readers::atom_moves(),
            "edit move_block parse:1 tables tokens",
        ),
        (
            "atom_handles",
            readers::atom_handles(),
            "blocks edit move_block parse:1 tables tokens",
        ),
        ("plain", readers::plain(), "tokens"),
        ("read_atoms", readers::read_atoms(), "parse:4"),
        (
            "editor_read",
            readers::editor_read(),
            "edit parse:4 tables tokens",
        ),
        (
            "moves_read",
            readers::moves_read(),
            "edit move_block parse:4 tables tokens",
        ),
        (
            "handles_read",
            readers::handles_read(),
            "blocks edit move_block parse:4 tables tokens",
        ),
    ] {
        std::fs::write(dir.join(format!("{name}.wasm")), bytes).unwrap();
        expected.push_str(&format!("{name}: {parts}\n"));
    }
    let script = r#"
const [dir, ...names] = process.argv.slice(1);
for (const name of names) {
  const bytes = await Bun.file(`${dir}/${name}.wasm`).arrayBuffer();
  const {memory, prepare, size, parse, edit, ...rest} =
    (await WebAssembly.instantiate(bytes)).instance.exports;
  const parts = Object.keys(rest).filter(key => typeof rest[key] === 'function');
  if (parse) parts.push('parse:' + parse.length);
  if (edit) {
    parts.push('edit');
    const text = new TextEncoder().encode('one\n\ntwo' + 'blocks');
    const at = prepare(text.length);
    new Uint8Array(memory.buffer, at, text.length).set(text);
    const answer = edit(0, 0, 8, text.length);
    const blocks = new TextDecoder().decode(new Uint8Array(memory.buffer, answer, size()));
    if (blocks === '[[0,3],[5,8]]') parts.push('blocks');
  }
  console.log(`${name}: ${parts.sort().join(' ')}`);
}
"#;
    let names = expected.lines().map(|line| line.split_once(':').unwrap().0);
    let found = run(Command::new("bun")
        .args(["-e", script])
        .arg(&dir)
        .args(names));
    assert_eq!(found, expected);
}

/// The closing marks are data of the function that recognizes atoms. A reader without atoms
/// that holds them has linked that function for nothing.
#[test]
fn only_a_reader_with_atoms_recognizes_them() {
    for (name, bytes, atoms) in [
        ("reader", readers::reader(), false),
        ("mapped", readers::mapped(), false),
        ("links", readers::links(), false),
        ("editor", readers::editor(), false),
        ("moves", readers::moves(), false),
        ("handles", readers::handles(), false),
        ("atoms", readers::atoms(), true),
        ("atom_moves", readers::atom_moves(), true),
        ("atom_handles", readers::atom_handles(), true),
        ("plain", readers::plain(), true),
        ("read_atoms", readers::read_atoms(), true),
        ("editor_read", readers::editor_read(), true),
        ("moves_read", readers::moves_read(), true),
        ("handles_read", readers::handles_read(), true),
    ] {
        let marks = "、。〉》".as_bytes();
        let found = bytes.windows(marks.len()).any(|part| part == marks);
        assert_eq!(found, atoms, "{name}");
    }
}

/// Cargo builds a package again when its features or those of a dependency differ.
#[test]
fn both_publishers_resolve_to_one_build() {
    let resolved = |features: &str| {
        let tree = run(Command::new(env!("CARGO"))
            .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/.."))
            .args(["tree", "--offline", "--locked", "--no-dedupe", "--depth=4"])
            .args(["--edges=normal,build", "--prefix=depth", "--format={p} {f}"])
            .args(["--package=exact-static-web", "--features", features]));
        let mut lines = tree.lines();
        let first = lines
            .find(|line| line.starts_with("1exact-web-readers "))
            .expect("the publisher embeds the readers");
        std::iter::once(first)
            .chain(lines.take_while(|line| !line.starts_with('1')))
            .map(String::from)
            .collect::<Vec<_>>()
    };
    assert_eq!(resolved(""), resolved("packed-toolchain"));
}
