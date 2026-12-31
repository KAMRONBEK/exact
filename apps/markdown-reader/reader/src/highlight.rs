//! Colours for code: comments, strings, numbers and the keywords that languages share.

const KEYWORDS: &[&str] = &[
    "abstract",
    "and",
    "as",
    "async",
    "await",
    "bool",
    "boolean",
    "break",
    "case",
    "catch",
    "char",
    "class",
    "component",
    "const",
    "continue",
    "crate",
    "def",
    "default",
    "defer",
    "del",
    "derive",
    "do",
    "done",
    "double",
    "elif",
    "else",
    "enum",
    "esac",
    "except",
    "export",
    "extends",
    "extension",
    "extern",
    "false",
    "fi",
    "final",
    "finally",
    "float",
    "fn",
    "for",
    "from",
    "func",
    "function",
    "go",
    "guard",
    "if",
    "impl",
    "implements",
    "import",
    "in",
    "int",
    "interface",
    "is",
    "lambda",
    "let",
    "long",
    "loop",
    "match",
    "mod",
    "module",
    "move",
    "mut",
    "namespace",
    "new",
    "nil",
    "none",
    "not",
    "null",
    "or",
    "override",
    "package",
    "pass",
    "private",
    "protected",
    "protocol",
    "pub",
    "public",
    "raise",
    "ref",
    "resource",
    "return",
    "select",
    "self",
    "static",
    "string",
    "struct",
    "super",
    "switch",
    "then",
    "this",
    "throw",
    "throws",
    "trait",
    "true",
    "try",
    "type",
    "typeof",
    "undefined",
    "union",
    "unsafe",
    "use",
    "using",
    "val",
    "var",
    "view",
    "void",
    "where",
    "while",
    "with",
    "yield",
];

struct Syntax {
    line: &'static [&'static str],
    block: Option<(&'static str, &'static str)>,
    quotes: &'static str,
    any_case: bool,
}

fn syntax(language: &str) -> Option<Syntax> {
    let (line, block, quotes): (&[&str], _, _) = match language {
        "rust" | "rs" => (&["//"], Some(("/*", "*/")), "\""),
        "js" | "jsx" | "javascript" | "ts" | "tsx" | "typescript" | "go" | "swift" | "kotlin"
        | "kt" | "java" | "c" | "h" | "cpp" | "c++" | "cs" | "csharp" | "objc" | "zig" | "dart"
        | "scala" | "php" | "contract" | "json" | "jsonc" | "json5" | "scss" | "proto" | "wgsl"
        | "glsl" => (&["//"], Some(("/*", "*/")), "\"'`"),
        "css" => (&[], Some(("/*", "*/")), "\"'"),
        "py" | "python" | "rb" | "ruby" | "sh" | "bash" | "zsh" | "shell" | "fish" | "yaml"
        | "yml" | "toml" | "make" | "makefile" | "dockerfile" | "perl" | "r" | "elixir" | "ini" => {
            (&["#"], None, "\"'")
        }
        "sql" | "lua" | "haskell" | "hs" | "ada" | "lean" => (&["--"], None, "\"'"),
        "html" | "xml" | "svg" => (&[], Some(("<!--", "-->")), "\"'"),
        _ => return None,
    };
    Some(Syntax {
        line,
        block,
        quotes,
        any_case: language == "sql",
    })
}

/// One update of a page can visit 65,536 list items, so longer code stays in one colour.
const RUN_LIMIT: usize = 20_000;

/// Cuts `code` into runs with a tone. The runs join to the same text.
pub(crate) fn highlight<'a>(code: &'a str, language: &str) -> Vec<(&'static str, &'a str)> {
    let mut runs = Vec::new();
    let Some(syntax) = syntax(&language.to_ascii_lowercase()) else {
        if !code.is_empty() {
            runs.push(("", code));
        }
        return runs;
    };
    let (mut at, mut plain) = (0, 0);
    while at < code.len() {
        let (tone, length) = token(&code[at..], code[..at].chars().next_back(), &syntax);
        if !tone.is_empty() {
            if plain < at {
                runs.push(("", &code[plain..at]));
            }
            runs.push((tone, &code[at..at + length]));
            plain = at + length;
        }
        at += length;
    }
    if runs.len() > RUN_LIMIT {
        return vec![("", code)];
    }
    if plain < at {
        runs.push(("", &code[plain..]));
    }
    runs
}

fn token(rest: &str, before: Option<char>, syntax: &Syntax) -> (&'static str, usize) {
    let to_line_end = |text: &str| text.find('\n').unwrap_or(text.len());
    // `#` starts a comment after a space, and `//` is part of an address after a colon.
    let comment = |mark: &&str| {
        rest.starts_with(*mark)
            && before.is_none_or(|c| {
                if *mark == "#" {
                    c.is_whitespace()
                } else {
                    c != ':'
                }
            })
    };
    if syntax.line.iter().any(comment) {
        return ("comment", to_line_end(rest));
    }
    if let Some((open, close)) = syntax.block {
        if let Some(body) = rest.strip_prefix(open) {
            let end = body.find(close).map(|at| at + open.len() + close.len());
            return ("comment", end.unwrap_or(rest.len()));
        }
    }
    let Some(first) = rest.chars().next() else {
        return ("", rest.len());
    };
    if syntax.quotes.contains(first) {
        let mut escaped = false;
        for (at, c) in rest.char_indices().skip(1) {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '\n' if first != '`' => break,
                c if c == first => return ("string", at + c.len_utf8()),
                _ => {}
            }
        }
        return ("", first.len_utf8());
    }
    let word = |c: char| c.is_alphanumeric() || c == '_';
    if !word(first) {
        return ("", first.len_utf8());
    }
    let length = rest
        .find(|c: char| !word(c) && !(first.is_ascii_digit() && c == '.'))
        .unwrap_or(rest.len());
    let text = &rest[..length];
    let known = |text: &str| KEYWORDS.binary_search(&text).is_ok();
    let keyword = known(text)
        || syntax.any_case && text.bytes().all(|b| b.is_ascii_uppercase()) && text.len() > 1;
    let tone = match () {
        () if first.is_ascii_digit() => "number",
        () if keyword => "keyword",
        () => "",
    };
    (tone, length)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tones(code: &str, language: &str) -> Vec<(&'static str, String)> {
        let runs = highlight(code, language);
        assert_eq!(runs.iter().map(|r| r.1).collect::<String>(), code);
        let toned = runs.into_iter().filter(|r| !r.0.is_empty());
        toned.map(|(tone, text)| (tone, text.to_owned())).collect()
    }

    #[test]
    fn keywords_are_in_the_order_that_the_search_needs() {
        assert!(KEYWORDS.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn names_words_and_leaves_addresses_and_open_quotes_alone() {
        assert_eq!(
            tones("let é = 1.5; // it's\nf(\"a\\\"b\")", "rust"),
            [
                ("keyword", "let".into()),
                ("number", "1.5".into()),
                ("comment", "// it's".into()),
                ("string", "\"a\\\"b\"".into())
            ]
        );
        assert_eq!(tones("curl http://a.b/#c don't", "sh"), []);
        assert_eq!(tones("SELECT x", "sql"), [("keyword", "SELECT".into())]);
        assert_eq!(tones("/* open", "c"), [("comment", "/* open".into())]);
        assert_eq!(tones("let x = 1", "text"), []);
        assert_eq!(tones(&"1 ".repeat(RUN_LIMIT), "c"), []);
    }
}
