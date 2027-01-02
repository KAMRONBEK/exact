//! Typed trampolines live in the provider target with its internal provider class.
use exact_module_schema::{codegen, FieldDecl, ModuleSchema, StreamContract, TypeRef};
use exact_plan::Plan;
use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::Path;

/// AppKit may exit as soon as the last session closes. All hooks share one deadline.
pub const FINISH_MAC_STREAMS: &str = r#"@MainActor func finishMacStreams() {
  NotificationCenter.default.post(
    name: Notification.Name("ExactMacClosingStreams"), object: DispatchTime.now() + 1)
}
"#;

pub const WORKER: &str = "\
bool exact_mac_calls_transfer(void *, void *);\n\
void *exact_ibex_local_bridge_create(void);\n\
void exact_ibex_local_bridge_complete(void *, uint64_t, bool, const uint8_t *, size_t);\n\
void exact_ibex_local_bridge_cancel(void *);\n\
void exact_ibex_local_bridge_free(void *);\n\
bool exact_ibex_carrier_call_local(void *, void *, const uint8_t *, size_t, const uint8_t *, size_t, void *, void (*)(void *, uint64_t, const uint8_t *, size_t, const uint8_t *, size_t), const uint8_t **, size_t *);\n";

macro_rules! session_calls {
    () => {
        "\
void exact_app_modules_take(void *, void *, bool, void (*)(void *, uint64_t, uint64_t, uint64_t, uint64_t, bool, uint32_t, uint32_t, const uint8_t *, size_t, const uint8_t *, size_t), void (*)(void *, uint64_t));\n\
bool exact_app_modules_live(void *, uint64_t);\n\
const uint8_t *exact_app_modules_issuer(void *, uint64_t, size_t *);\n\
bool exact_app_modules_publish(void *, uint64_t, const uint8_t *, size_t, bool *);\n\
bool exact_app_modules_reply(void *, uint64_t, bool, const uint8_t *, size_t);\n"
    };
}

pub const HEADER: &str = concat!(
    "\
bool exact_app_module_activation(void *, const char *, const char *, const uint8_t *, size_t);\n\
bool exact_app_module_emit(void *, const char *, const char *, const uint8_t *, size_t);\n",
    session_calls!(),
    "void exact_app_modules_elements(void *, const uint8_t *, size_t, void *, void (*)(void *, uint32_t));\n"
);

pub fn ios_header(collection: bool) -> String {
    // A collection passes a Presentation pointer to the six operations it implements.
    let mut header = if collection { session_calls!() } else { HEADER }.to_owned();
    header.push_str("bool exact_app_modules_retire(void *, uint64_t);\n");
    if collection {
        header = header.replace("exact_app_modules_", "exact_origin_modules_");
    }
    header
}

/// Bind the names that the host calls to the entries of a collection's archive.
pub fn mac_collection(header: &mut String, swift: &mut String) {
    header.push_str(&session_calls!().replace("exact_app_modules_", "exact_origin_modules_"));
    collection_aliases(swift);
}

pub(in crate::build) fn collection_aliases(swift: &mut String) {
    for op in ["take", "live", "issuer", "publish", "reply"] {
        writeln!(
            swift,
            "let exact_app_modules_{op} = exact_origin_modules_{op}"
        )
        .unwrap();
    }
}

#[test]
fn collection_bridge_declares_only_the_six_session_operations() {
    let header = ios_header(true);
    assert_eq!(header.lines().count(), 6, "{header}");
    for op in ["take", "live", "issuer", "publish", "reply", "retire"] {
        assert!(header.contains(&format!("exact_origin_modules_{op}(")));
    }
}

/// Each selected media feature extends the same module instance.
pub(in crate::build) fn provider_type(
    schema: &ModuleSchema,
    module: &str,
    out: &mut String,
) -> String {
    use exact_module_schema::local::media;
    let mut provider = codegen::swift_provider(module);
    if schema.package_id != media::PACKAGE_ID {
        return provider;
    }
    if schema
        .streams
        .iter()
        .any(|stream| stream.name == media::LEVEL)
    {
        provider.insert_str(0, "Metered");
    }
    if schema.slice(media::CAMERA).is_some() {
        let records = schema.slice(media::AUDIO).is_some() || schema.slice(media::VIDEO).is_some();
        let base = if records {
            provider.as_str()
        } else {
            "ExactModule"
        };
        writeln!(out, "typealias PhotoBase = {base}").unwrap();
        if schema.slice(media::VIDEO).is_some() {
            out.push_str("extension PhotoProvider: MoviePreview {}\n");
        }
        return "PhotoProvider".into();
    }
    provider
}

fn record(schema: &ModuleSchema, fields: &[FieldDecl], depth: usize) -> Option<String> {
    let layout = fields
        .iter()
        .filter_map(|field| {
            let value = layout(schema, &field.ty, depth)?;
            Some(format!("{:?}: {value}", field.name))
        })
        .collect::<Vec<_>>();
    (!layout.is_empty()).then(|| format!(".record([{}])", layout.join(", ")))
}

fn layout(schema: &ModuleSchema, ty: &TypeRef, depth: usize) -> Option<String> {
    match ty {
        TypeRef::Bytes { .. } => Some(".bytes".into()),
        TypeRef::Option { inner } => layout(schema, inner, depth),
        TypeRef::List { item, .. } => {
            layout(schema, item, depth).map(|child| format!(".list({child})"))
        }
        TypeRef::Named { name } if depth < schema.shapes.len() => {
            let shape = schema.shapes.iter().find(|s| s.name == *name)?;
            record(schema, &shape.fields, depth + 1)
        }
        _ => None,
    }
}

pub(super) fn input(schema: &ModuleSchema, fields: &[FieldDecl]) -> String {
    match record(schema, fields, 0) {
        Some(layout) => format!("ExactByteLayout{layout}.transcode(bytes, toProvider: true)"),
        None => "bytes".into(),
    }
}

// Check the original Int64. The plan represents both int and number as binary64.
// Named records check their own fields in encode(to:).
fn integer_predicate(ty: &TypeRef, optional: bool) -> Option<String> {
    let inner = match ty {
        TypeRef::Option { inner } => inner.as_ref(),
        _ if optional => ty,
        TypeRef::Int { .. } => return Some("$0.magnitude <= 9_007_199_254_740_991".into()),
        TypeRef::List { item, .. } => {
            return integer_predicate(item, false).map(|p| format!("$0.allSatisfy({{ {p} }})"))
        }
        _ => return None,
    };
    integer_predicate(inner, false).map(|p| format!("$0.map({{ {p} }}) ?? true"))
}

pub(super) fn encode(schema: &ModuleSchema, ty: &TypeRef) -> String {
    if matches!(ty, TypeRef::Bytes { .. }) {
        return "ExactByteLayout.reply(result, beside: bytes.first == 0xfe)".into();
    }
    let value = match integer_predicate(ty, false) {
        Some(predicate) => format!("_ExactUnsafeInteger.checked(result) {{ {predicate} }}"),
        None => "result".into(),
    };
    let json = format!("JSONEncoder().encode({value})");
    match layout(schema, ty, 0) {
        Some(layout) => format!(
            "ExactByteLayout{layout}.transcode({json}, toProvider: false, beside: bytes.first == 0xfe)"
        ),
        None => json,
    }
}

fn codable_record(name: &str, fields: &[FieldDecl], out: &mut String) {
    let name = codegen::swift_type_name(name);
    if !fields.iter().any(|f| {
        f.optional
            || matches!(f.ty, TypeRef::Option { .. })
            || integer_predicate(&f.ty, false).is_some()
    }) {
        writeln!(out, "extension {name}: Codable {{}}").unwrap();
        return;
    }
    // Synthesized Encodable omits nil properties. A record has every key,
    // with null for an empty option. Decodable still supplies CodingKeys.
    writeln!(out, "extension {name}: Codable {{").unwrap();
    out.push_str(
        "  public func encode(to encoder: Swift.Encoder) throws {
    var fields = encoder.container(keyedBy: CodingKeys.self)
",
    );
    for field in fields {
        let key = codegen::swift_member(&field.name);
        let value = match integer_predicate(&field.ty, field.optional) {
            Some(predicate) => format!(
                "_ExactUnsafeInteger.checked(self.{key}, at: encoder.codingPath + [CodingKeys.{key}]) {{ {predicate} }}"
            ),
            None => format!("self.{key}"),
        };
        writeln!(out, "    try fields.encode({value}, forKey: .{key})").unwrap();
    }
    out.push_str("  }\n}\n");
}

pub(in crate::build) fn adapter(
    schema: &ModuleSchema,
    module: &str,
    provider_type: &str,
    out: &mut String,
) {
    adapter_for(schema, module, provider_type, &[], out)
}

pub(super) fn adapter_for(
    schema: &ModuleSchema,
    module: &str,
    provider_type: &str,
    images: &[String],
    out: &mut String,
) {
    let slices: Vec<_> = schema.slices.iter().map(|s| s.name.as_str()).collect();
    let types = codegen::reachable_types(schema, &slices);
    for shape in types.shapes {
        codable_record(&shape.name, &shape.fields, out);
    }
    for e in types.enums {
        writeln!(
            out,
            "extension {}: Codable {{}}",
            codegen::swift_type_name(&e.name)
        )
        .unwrap();
    }
    return_if!(
        schema.operations.is_empty()
            && schema.published_values.is_empty()
            && schema.streams.is_empty()
    );
    for op in &schema.operations {
        let arg = codegen::args_name(schema, op);
        writeln!(out, "extension {arg}: Decodable {{}}").unwrap();
    }
    for (_, args) in codegen::keyed_streams(schema) {
        writeln!(out, "extension {args}: Decodable {{}}").unwrap();
    }
    writeln!(out,r#"
@MainActor public func {module}Invoke(_ instance: ExactModule, _ name: String, _ context: CallContext, _ bytes: Data, _ publish: @MainActor (Data) async -> Bool = {{ _ in false }}) async throws -> Data {{
  guard let provider = instance as? {provider_type} else {{ throw ModuleCallError.declaredRefusal(reason: "wrong provider") }}
  switch name {{"#).unwrap();
    for op in &schema.operations {
        let name = &op.name;
        let method = codegen::swift_member(name);
        let arg = codegen::args_name(schema, op);
        let result = codegen::swift_type(&op.result, false);
        let decode = match op.args.as_slice() {
            // The bytes decode off the main actor, and the call can be cancelled meanwhile.
            [field] if !field.optional && matches!(field.ty, TypeRef::Bytes { .. }) => {
                let key = &field.name;
                let label = codegen::swift_label(key);
                format!(
                    "{arg}({label}: try await ExactByteLayout.argument(bytes, named: {key:?}))
    try Swift.Task.checkCancellation()"
                )
            }
            _ => format!(
                "try JSONDecoder().decode({arg}.self, from: {})",
                input(schema, &op.args)
            ),
        };
        let guard = if op.requires_user_activation {
            r#"    guard context.userActivation && context.foreground else { throw ModuleCallError.presentationRefused }
"#
        } else if op.requires_foreground {
            r#"    guard context.foreground else { throw ModuleCallError.declaredRefusal(reason: "\(name) requires a foreground app") }
"#
        } else {
            ""
        };
        writeln!(out, "  case {name:?}:").unwrap();
        if images
            .iter()
            .any(|key| *key == format!("{}.{name}", schema.package_id))
        {
            // A reader consumes bytes directly. Avoid an array of JSON numbers on the main actor.
            // Swift can silently erase @MainActor from an async function type. Resolve the
            // overload before calling it so an isolated method gets a build diagnostic.
            writeln!(out, r#"    if context.origin == .internal {{
      @concurrent func image() async throws -> Data {{
        struct _MainActorRead {{
          @available(*, unavailable, message: "Declare `nonisolated func {method}` to read pictures off the main thread.")
          func callAsFunction(_ context: CallContext, _ args: {arg}) async throws -> {result} {{ throw CancellationError() }}
        }}
        typealias _Read = (CallContext, {arg}) async throws -> {result}
        func background(_ read: @escaping _Read) -> _Read {{ read }}
        func background(_ read: @MainActor (CallContext, {arg}) async throws -> {result}) -> _MainActorRead {{ _MainActorRead() }}
        let read = background(provider.{method}(context:args:))
        let args = {decode}
        try args.validate()
        let value = try await read(context, args)
        try Swift.Task.checkCancellation()
        guard value.body.count <= 32 * 1024 * 1024, !value.type.utf8.contains(0) else {{ throw URLError(.cannotDecodeContentData) }}
        var reply = Data(value.type.utf8)
        reply.append(0)
        reply.append(contentsOf: value.body)
        return reply
      }}
      return try await image()
    }}"#).unwrap();
        }
        writeln!(
            out,
            r#"{guard}    let args = {decode}
    try args.validate()
    let call: (CallContext, {arg}) async throws -> {result} = provider.{method}(context:args:)"#
        )
        .unwrap();
        if op.result == TypeRef::Unit {
            out.push_str("    try await call(context, args)\n    return Data(\"null\".utf8)\n");
        } else {
            let output = encode(schema, &op.result);
            writeln!(
                out,
                r#"    let result = try await call(context, args)
    try Swift.Task.checkCancellation()
    return try {output}"#
            )
            .unwrap();
        }
    }
    for stream in &schema.streams {
        let item = codegen::swift_type(&stream.item, false);
        let name = &stream.name;
        let member = codegen::swift_member(name);
        let output = encode(schema, &stream.item);
        let mut args = "";
        writeln!(out, "  case {name:?}:").unwrap();
        if let Some((_, ty)) = codegen::keyed_streams(schema).find(|(st, _)| st.name == *name) {
            args = ", args: args";
            let input = input(schema, &stream.args);
            writeln!(
                out,
                "    let args = try JSONDecoder().decode({ty}.self, from: {input})
    try args.validate()"
            )
            .unwrap();
        }
        if matches!(stream.contract, StreamContract::LatestValue { .. }) {
            writeln!(
                out,
                r#"    let latest = ExactLatestSamples<{item}>(provider.context)
    return try await latest.observe(provider.{member}(context: context{args}), publish) {{ result in
      try {output}
    }}"#
            )
            .unwrap();
            continue;
        }
        writeln!(
            out,
            r#"    var last: Data?
    try await exactSamples(provider.{member}(context: context{args})) {{ (result: {item}) in
      try Swift.Task.checkCancellation()
      let sample = try {output}
      guard await publish(sample) else {{ throw CancellationError() }}
      last = sample
    }}
    return last ?? Data()"#
        )
        .unwrap();
    }
    for value in &schema.published_values {
        let result = codegen::swift_type(&value.ty, false);
        let name = &value.name;
        let member = codegen::swift_member(name);
        let output = encode(schema, &value.ty);
        writeln!(
            out,
            r#"  case {name:?}:
    let result: {result} = provider.{member}
    return try {output}"#
        )
        .unwrap();
    }
    out.push_str("  default: throw ModuleCallError.declaredRefusal(reason: name)\n  }\n}\n");
    if !schema.streams.is_empty() {
        out.push_str(include_str!("../../../../native-views/Samples.swift"));
    }
    if schema
        .streams
        .iter()
        .any(|stream| matches!(stream.contract, StreamContract::LatestValue { .. }))
    {
        out.push_str(include_str!("../../../../native-views/LatestSamples.swift"));
    }
}

/// The compiler's errors with their notes, by path in the app. `text` itself when it has none.
pub(super) fn swift_errors(text: String, lock: &Path) -> String {
    let app = lock.ancestors().nth(2).unwrap_or(lock);
    // The compiler drops the current directory from a path, and SwiftPM resolves links.
    let cwd = std::env::current_dir().unwrap_or_default();
    let real = app.canonicalize().unwrap_or(app.into());
    let roots = [app, app.strip_prefix(cwd).unwrap_or(app), &real];
    let mut errors = Vec::new();
    for line in text.lines() {
        // An indented or numbered line belongs to the excerpt below an error.
        let excerpt = line.starts_with(|c: char| c.is_whitespace() || c.is_ascii_digit());
        // Swift Build writes `error: path:1:8 message`.
        let bare = line.strip_prefix("error: ").unwrap_or(line);
        let place = roots
            .iter()
            .find_map(|root| bare.strip_prefix(&format!("{}/", root.display())));
        let found = line.contains(": error: ") || line.contains(": note: ");
        let shown = place.unwrap_or(line);
        if (found || (place.is_some() && bare != line)) && !excerpt && !errors.contains(&shown) {
            errors.push(shown);
        }
    }
    if errors.is_empty() {
        return text;
    }
    // These are linked only into an app with a module that may read files.
    let explained = errors.iter().map(|line| {
        match line.rsplit_once("'ExactModuleContext' has no member ") {
            Some((_, "'withFile'" | "'readFile'" | "'releasePickedFile'")) => format!("{line}. Declare `requires fs.read` in module.contract and grant `fs.read app:/tmp` in app.json."),
            _ => line.to_string(),
        }
    });
    explained.collect::<Vec<_>>().join("\n")
}

// A bare slash after an operand is division. In expression position a bare
// regex ends on the same line. Only a hash-delimited regex can span lines.
fn starts_regex(code: &str) -> bool {
    let before = code.trim_end_matches([' ', '\t', '\r']);
    before.is_empty()
        || before.ends_with(|c: char| "\n([{,:;=+-*%&|<>".contains(c))
        || matches!(
            before
                .rsplit(|c: char| !c.is_alphanumeric() && c != '_')
                .next(),
            Some("return" | "throw" | "case" | "in" | "try" | "await" | "yield")
        )
        || (before.ends_with(['?', '!']) && before.len() < code.len())
}

fn regex_end<'a>(body: &'a str, hashes: &str) -> Option<&'a str> {
    let multiline = !hashes.is_empty()
        && body
            .trim_start_matches([' ', '\t'])
            .starts_with(['\r', '\n']);
    let mut escaped = false;
    for (at, ch) in body.char_indices() {
        if !multiline && matches!(ch, '\n' | '\r') {
            break;
        }
        if !escaped && ch == '/' {
            if let Some(after) = body[at + 1..].strip_prefix(hashes) {
                return Some(after);
            }
        }
        escaped = !escaped && ch == '\\';
    }
    None
}

/// Read provider declarations without mistaking examples in comments or strings for code.
/// Keep line breaks so a diagnostic still points to the original declaration.
fn swift_code(text: &str, path: Option<&Path>) -> String {
    let warn = |rest: &str| {
        if let Some(path) = path {
            let line = text[..text.len() - rest.len()].matches('\n').count() + 1;
            eprintln!(
                "{}:{line}: warning: could not read the Swift literal. Check its delimiters. Record scanning resumes on the next line.",
                path.display()
            );
        }
    };
    enum Skip<'a> {
        Comment,
        Quoted { end: String, hashes: &'a str },
        Parenthesis,
    }
    use Skip::*;
    let mut stack = Vec::new();
    let mut code = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(ch) = rest.chars().next() {
        let tail = &rest[ch.len_utf8()..];
        if ch == '\n' {
            code.push(ch);
        }
        match stack.last() {
            Some(Quoted { end, hashes }) => {
                if ch == '\n' && !end.starts_with("\"\"\"") {
                    warn(rest);
                    stack.pop();
                } else if let Some(after) = rest.strip_prefix(end) {
                    stack.pop();
                    rest = after;
                    continue;
                } else if ch == '\\' {
                    if let Some(escaped) = tail.strip_prefix(hashes) {
                        let mut chars = escaped.chars();
                        match chars.next() {
                            Some('(') => stack.push(Parenthesis),
                            Some('\n') => code.push('\n'),
                            _ => {}
                        }
                        rest = chars.as_str();
                        continue;
                    }
                }
            }
            Some(Comment) if rest.starts_with("*/") => {
                stack.pop();
                rest = &rest[2..];
                continue;
            }
            _ if rest.starts_with("/*") => {
                stack.push(Comment);
                rest = &rest[2..];
                code.push(' ');
                continue;
            }
            Some(Comment) => {}
            _ if rest.starts_with("//") => {
                rest = rest.trim_start_matches(|c| c != '\n');
                continue;
            }
            _ if ch == '#' && rest.trim_start_matches('#').starts_with('/')
                || ch == '/'
                    && !tail.starts_with(|c: char| c.is_whitespace() || c == ')')
                    && starts_regex(&code) =>
            {
                let slash = rest.trim_start_matches('#');
                let hashes = &rest[..rest.len() - slash.len()];
                let after = regex_end(&slash[1..], hashes).unwrap_or_else(|| {
                    warn(rest);
                    rest.trim_start_matches(|c| c != '\n')
                });
                code.push('0');
                code.extend(rest[..rest.len() - after.len()].matches('\n').map(|_| '\n'));
                rest = after;
                continue;
            }
            _ if ch == '"' || ch == '#' && rest.trim_start_matches('#').starts_with('"') => {
                let quoted = rest.trim_start_matches('#');
                let hashes = &rest[..rest.len() - quoted.len()];
                let quotes = if quoted.starts_with("\"\"\"") { 3 } else { 1 };
                let end = format!("{}{hashes}", &quoted[..quotes]);
                stack.push(Quoted { end, hashes });
                rest = &quoted[quotes..];
                // Keep an operand so a following slash still means division.
                code.push('0');
                continue;
            }
            Some(Parenthesis) if ch == '(' => stack.push(Parenthesis),
            Some(Parenthesis) if ch == ')' => {
                stack.pop();
            }
            Some(Parenthesis) => {}
            None if ch != '\n' => code.push(ch),
            None => {}
        }
        rest = tail;
    }
    code
}

pub(super) fn declares_history(text: &str) -> bool {
    const NAME: &str = "ExactNavigationHistory";
    text.contains(NAME)
        && swift_words(&swift_code(text, None)).any(|word| word.trim_matches('`') == NAME)
}

pub(super) fn supplies_measurement(text: &str) -> bool {
    const LABEL: &str = "measureAtWidth";
    if !text.contains(LABEL) {
        return false;
    }
    let code = swift_code(text, None);
    let mut words = swift_words(&code).peekable();
    while let Some(word) = words.next() {
        if word.trim_matches('`') == LABEL && words.peek() == Some(&":") {
            return true;
        }
    }
    false
}

pub(super) fn declares_controller(text: &str) -> bool {
    if !text.contains("viewController") {
        return false;
    }
    let mut scopes = Vec::new();
    let code = swift_code(text, None);
    for section in code.split_inclusive(['{', '}']) {
        let mut class = false;
        let mut variable = false;
        let words = section.split(|ch: char| !ch.is_alphanumeric() && ch != '_');
        for word in words.filter(|w| !w.is_empty()) {
            if variable && word == "viewController" && scopes.last() == Some(&true) {
                return true;
            }
            if word == "class" {
                class = true;
            } else if matches!(word, "func" | "var" | "let") {
                class = false;
            }
            variable = word == "var";
        }
        if section.ends_with('{') {
            scopes.push(class);
        } else {
            scopes.pop();
        }
    }
    false
}

/// Leave Swift in charge of evaluating build conditions. Each branch requires
/// all earlier branches in the same chain to be false.
fn swift_condition(line: &str, stack: &mut Vec<Vec<String>>) {
    if let Some(test) = line.strip_prefix("#if") {
        stack.push(vec![format!("({})", test.trim())]);
    } else if line.starts_with("#endif") {
        stack.pop();
    } else if let Some(rest) = line.strip_prefix("#else") {
        if let Some(branch) = stack.last_mut() {
            branch.last_mut().unwrap().insert(0, '!');
            if let Some(test) = rest.strip_prefix("if") {
                branch.push(format!("({})", test.trim()));
            }
        }
    }
}

fn swift_words(mut line: &str) -> impl Iterator<Item = &str> {
    std::iter::from_fn(move || {
        line = line.trim_start();
        let first = line.chars().next()?;
        let ident = |ch: char| ch.is_alphanumeric() || matches!(ch, '_' | '`');
        let len = if ident(first) {
            line.find(|c| !ident(c)).unwrap_or(line.len())
        } else {
            first.len_utf8()
        };
        let (word, rest) = line.split_at(len);
        line = rest;
        Some(word)
    })
}

#[derive(Default)]
pub(super) struct RecordProtocols {
    requested: BTreeMap<String, String>,
    declared: BTreeMap<String, String>,
}

fn add_condition(records: &mut BTreeMap<String, String>, name: &str, stack: &[Vec<String>]) {
    let condition = stack.concat().join(" && ");
    records
        .entry(name.trim_matches('`').to_owned())
        .and_modify(|old| {
            if condition.is_empty() {
                old.clear();
            } else if !old.is_empty() && *old != condition {
                write!(old, " || {condition}").unwrap();
            }
        })
        .or_insert(condition);
}

impl RecordProtocols {
    pub(super) fn read(&mut self, module: &str, path: &Path, text: &str) {
        if !text.contains("Fields") {
            return;
        }
        let code = swift_code(text, Some(path));
        let mut stack = Vec::new();
        let mut scopes = Vec::new();
        let mut header = Vec::new();
        let mut previous = "";
        for line in code.lines() {
            let line = line.trim_start();
            if line.starts_with('#') {
                swift_condition(line, &mut stack);
                continue;
            }
            for word in swift_words(line) {
                match word {
                    "{" => {
                        let owner = self.header(module, &header, &stack);
                        scopes.push(owner);
                        header.clear();
                    }
                    "}" => {
                        scopes.pop();
                        header.clear();
                    }
                    ";" | "func" | "let" | "var" => header.clear(),
                    "extension" | "struct" | "class" | "enum" | "actor" | "protocol"
                    | "typealias"
                        if previous != "import" =>
                    {
                        header.clear();
                        header.push(word);
                    }
                    _ if header.is_empty() => {}
                    _ => {
                        if let ([kind], Some(Some(record)), "Fields" | "`Fields`") =
                            (header.as_slice(), scopes.last(), word)
                        {
                            if *kind != "extension" {
                                add_condition(&mut self.declared, record, &stack);
                            }
                        }
                        header.push(word);
                    }
                }
                previous = word;
            }
        }
    }

    // Read only the inheritance clause. A key path such as \Reply.Fields
    // can name a stored property. Only the provider module owns this reply.
    fn header<'a>(
        &mut self,
        module: &str,
        words: &[&'a str],
        stack: &[Vec<String>],
    ) -> Option<&'a str> {
        let (kind, rest) = words.split_first()?;
        if *kind == "typealias" {
            return None;
        }
        let rest = rest.split(|w| *w == "where").next()?;
        let mut clauses = rest.split(|w| matches!(*w, ":" | "," | "&"));
        let target = clauses.next()?;
        let local = |path: &[&'a str]| match path {
            [name] => Some(*name),
            [prefix, ".", name] if prefix.trim_matches('`') == module => Some(*name),
            _ => None,
        };
        for mut parent in clauses {
            while let ["@", _, more @ ..] = parent {
                parent = more;
            }
            if let [record @ .., ".", "Fields" | "`Fields`"] = parent {
                if let Some(record) = local(record) {
                    add_condition(&mut self.requested, record, stack);
                }
            }
        }
        if *kind == "extension" {
            local(target)
        } else {
            None
        }
    }

    // A provider can supply its own nested type in another file or only on one host.
    pub(super) fn selected(mut self) -> BTreeMap<String, String> {
        self.requested.retain(|record, condition| {
            let Some(own) = self.declared.get(record) else {
                return true;
            };
            if own.is_empty() || own == condition {
                return false;
            }
            *condition = if condition.is_empty() {
                format!("!({own})")
            } else {
                format!("({condition}) && !({own})")
            };
            true
        });
        self.requested
    }
}

/// An error in the generated calls comes from a method that the module's class lacks. Move it to
/// that class, with the declaration that the calls need.
pub(super) fn at_class(error: String, provider: &super::local::Provider) -> String {
    let class = provider.sources.iter().find_map(|path| {
        let text = std::fs::read_to_string(path).ok()?;
        let is_class = |line: &str| line.contains("class ") && line.contains(": ExactModule");
        let at = swift_code(&text, None).lines().position(is_class)?;
        Some(format!("{}:{}:1", path.display(), at + 1))
    });
    let generated = format!("{}Bindings.swift:", provider.module);
    let moved = |line: &str| {
        let (place, message) = line.split_once(&generated)?.1.split_once(": error: ")?;
        let at = place.split(':').next()?.parse::<usize>().ok()?;
        let call = provider.bindings.lines().nth(at.checked_sub(1)?)?;
        let wanted = (call.trim().strip_prefix("let call: (CallContext, "))
            .and_then(|call| call.split_once(") async throws -> "))
            .and_then(|(args, rest)| Some((args, rest.split_once(" = provider.")?)))
            .map(|(args, (result, method))| {
                let name = method.split('(').next().unwrap_or(method);
                let isolation = if provider.bindings.contains(&format!("background(provider.{method})")) {
                    "nonisolated "
                } else {
                    ""
                };
                format!(". Declare `{isolation}func {name}(context: CallContext, args: {args}) async throws -> {result}`")
            });
        let class = class.as_ref()?;
        Some(format!(
            "{class}: error: {message}{}",
            wanted.unwrap_or_default()
        ))
    };
    let lines = error.lines().map(|line| moved(line).unwrap_or(line.into()));
    lines.collect::<Vec<_>>().join("\n")
}

#[derive(Debug)]
pub(super) struct Operation {
    pub(super) key: String,
    pub(super) module: String,
    pub(super) name: String,
    pub(super) grants: String,
    pub(super) reads_picks: bool,
    pub(super) stream: bool,
}

// This file belongs to the host. Only the session owner may acquire a live instance
// and bind its grants. The registration library never sees AppModuleHost.
pub(super) const HOST: &str = r#"import Foundation
import struct ExactModules.CallContext
@MainActor func invokeAppModule(_ host: AppModuleHost, _ target: String, _ context: CallContext, _ bytes: Data, _ publish: @MainActor (Data) -> Bool = { _ in false }) async throws -> Data {
  try await invokeRegisteredModule({ type, grants in
    guard let provider = host.module(type) else { return nil }
    (host.services as? ExactSDKHost)?.bind(provider.context, context, grants: grants)
    return provider
  }, target, context, bytes, publish)
}
"#;

pub(super) fn host(script_streams: bool) -> String {
    if script_streams {
        HOST.replace("invokeAppModule(", "invokeStreamingModule(")
            .replace("(Data) -> Bool", "(Data) async -> Bool")
    } else {
        HOST.into()
    }
}

pub(super) fn registry(
    entries: &[Operation],
    commands: &str,
    start: &str,
    separate: bool,
    script_streams: bool,
    out: &mut String,
) {
    if entries.iter().any(|op| op.reads_picks) {
        out.push_str("@_spi(Picker) import ExactAppModules\n");
    }
    let mut operations = String::new();
    for Operation {
        key,
        module,
        name,
        grants,
        reads_picks,
        stream,
    } in entries
    {
        writeln!(operations, "  case {key:?}:").unwrap();
        if separate {
            writeln!(
                operations,
                "    if let provider = resolve({module}Provider(), [{grants}]) {{"
            )
            .unwrap();
        } else {
            writeln!(
                operations,
                r#"    if let provider = host.module({module}Provider()) {{
      (host.services as? ExactSDKHost)?.bind(provider.context, context, grants: [{grants}])"#
            )
            .unwrap();
            if *reads_picks {
                operations.push_str(
                    "      let sdk = host.services as? ExactSDKHost
      sdk?.pickedFileArguments(bytes, for: context)
      defer { sdk?.pickedFileArguments(nil, for: context) }
",
                );
            }
        }
        let callback = if script_streams && !stream {
            ""
        } else {
            ", publish"
        };
        let call =
            format!("try await {module}Invoke(provider, {name:?}, context, bytes{callback})");
        if *stream && !script_streams {
            writeln!(
                operations,
                r#"      let value = {call}
      guard !value.isEmpty else {{ throw ModuleCallError.declaredRefusal(reason: "empty stream") }}
      return value"#
            )
            .unwrap();
        } else {
            writeln!(operations, "      return {call}").unwrap();
        }
        operations.push_str("    }\n");
    }
    let (imports, access, entry, default) = if separate {
        ("import ExactModules", "@inline(never) public ",
        "invokeRegisteredModule(_ resolve: @MainActor (ExactModule.Type, Set<String>) -> ExactModule?", "")
    } else {
        (
            "import struct ExactModules.CallContext\nimport enum ExactModules.ModuleCallError",
            "",
            if script_streams {
                "invokeStreamingModule(_ host: AppModuleHost"
            } else {
                "invokeAppModule(_ host: AppModuleHost"
            },
            " = { _ in false }",
        )
    };
    let suspend = if script_streams { "async " } else { "" };
    writeln!(out,r#"
import Foundation
{imports}
{access}func appModuleCommand(_ target: String) -> (String, String)? {{
  switch target {{
{commands}
  default: return nil
  }}
}}

@MainActor {access}func startAppModules(_ start: @MainActor (ExactModule.Type) -> Void) {{
{start}}}

@MainActor {access}func {entry}, _ target: String, _ context: CallContext, _ bytes: Data, _ publish: @MainActor (Data) {suspend}-> Bool{default}) async throws -> Data {{
  switch target {{
{operations}
  default: break
  }}
  throw ModuleCallError.declaredRefusal(reason: target)
}}"#).unwrap();
}

pub const VIEW_ONLY_ACK:&str = "@MainActor func completeModuleCommands(_ view: SessionView, _ accepted: Bool) { AppModuleHost.attached(to: view)?.applied(accepted) }\n";

/// A development build names the action behind a call that was refused for want of a press.
pub fn notice(development: bool) -> &'static str {
    if development {
        include_str!("../../../../native-views/CallNotice.swift")
    } else {
        "extension AppModuleHost { @inline(__always) func noteRefusal<C>(_: UnsafeMutableRawPointer, _: C, _: String, _: Error, live: () -> Bool) {} }\n"
    }
}

pub(crate) fn pump(
    modules: bool,
    (js, queries): (bool, bool),
    views: bool,
    hatches: bool,
    out: &mut String,
) {
    if modules || views {
        out.push_str(super::NAVIGATION_ITEM_HOOK);
    }
    if views {
        out.push_str(super::NATIVE_VIEW_HOOKS);
        if !modules {
            out.push_str(VIEW_ONLY_ACK);
        }
    } else if modules || hatches {
        out.push_str("@MainActor func disposeNativeViews(_ view: SessionView) { AppModuleHost.detach(from: view) }\n");
    }
    if hatches {
        out.push_str(super::HATCH_HOOKS);
    }

    if queries {
        out.push_str(if modules {
            // An answer can lead to a call, which the second pass sends.
            "@MainActor func pumpIbexCarrier(_ view: SessionView) -> Bool {\n  for _ in 0..<2 {\n    view.pumpAppModules()\n    _ = pumpQueries(view)\n  }\n  return false\n}\n"
        } else {
            "@MainActor func pumpIbexCarrier(_ view: SessionView) -> Bool { pumpQueries(view) }\n"
        });
        return;
    }
    match (modules,js) {
        (true,true) => out.push_str(r#"
@MainActor func pumpIbexCarrier(_ view: SessionView) -> Bool {
  guard let session = view.session else { return false }
  for _ in 0..<2 {
    view.pumpAppModules()
    if let worker = IbexCarrierHost.attached(to: view), !worker.pump(session) {
      view.refuse("The app worker stopped. Reopen this screen.")
      break
    }
  }
  return false
}
"#),
        (true,false) => out.push_str("@MainActor func pumpIbexCarrier(_ view: SessionView) -> Bool { view.pumpAppModules(); return false }\n"),
        (false,true) => out.push_str(r#"
@MainActor func pumpIbexCarrier(_ view: SessionView) -> Bool {
  guard let session = view.session, let worker = IbexCarrierHost.attached(to: view) else { return false }
  if !worker.pump(session) {
    view.refuse("The app worker stopped. Reopen this screen.")
  }
  return false
}
extension SessionView {
  @inline(__always) func transferIbexImports(_: UnsafeMutableRawPointer?) -> Bool { false }
  @inline(__always) func dispatchIbexImports() {}
}
"#),
        (false,false) => {}
    }
}

/// UIKit reports a window drag from iOS 26, so an app that reads it cannot support less.
pub(super) fn check_window_resize(plan: &Plan, app: &Path) -> Result<(), String> {
    if !super::local::calls(plan).any(|m| {
        plan.str(m.package) == "local/window-resize" && plan.str(m.declared) == "windowResize"
    }) {
        return Ok(());
    }
    let manifest = contract::Manifest::read(app)?;
    if manifest.json.pointer("/host/ios/minimumOS").is_none()
        || exact_apple_stamp::plist::minimum_os(&manifest, Some("26.0")).is_err()
    {
        return Err("windowResize needs iOS 26 or later. Set host.ios.minimumOS to \"26.0\" or remove windowResize.".into());
    }
    Ok(())
}
