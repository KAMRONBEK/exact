//! App-code capability table, host matrix, ABI constants, and host/language refusals generated
//! from `app-library/tables/capabilities.toml` (LLP 1279.000 D1, P15).

use std::fmt::Write as _;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AbiLimit {
    pub name: &'static str,
    pub c_name: &'static str,
    pub js_name: &'static str,
    pub kt_name: &'static str,
    pub value: usize,
    pub doc: &'static str,
    pub reason: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AbiConst {
    pub name: &'static str,
    pub c_name: &'static str,
    pub value: u8,
    pub doc: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AbiSubEnum {
    pub rust_mod: &'static str,
    pub js_prefix: &'static str,
    pub kt_prefix: &'static str,
    pub items: &'static [AbiConst],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LanguageRow {
    pub id: &'static str,
    pub label: &'static str,
    pub file: &'static str,
    pub compiled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HostMinimum {
    pub language: &'static str,
    pub host: Host,
    pub major: u32,
    pub version: &'static str,
    pub refusal: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HostRefusal {
    pub id: &'static str,
    pub capability: &'static str,
    pub host: Host,
    pub sentence: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limit {
    pub name: &'static str,
    pub reason: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellStatus {
    Works,
    Gap {
        date: &'static str,
        reason: &'static str,
    },
    Refused {
        sentence: &'static str,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub language: &'static str,
    pub host: Host,
    pub status: CellStatus,
    pub tests: &'static [&'static str],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Capability {
    pub id: &'static str,
    pub name: &'static str,
    pub summary: &'static str,
    pub grant: &'static str,
    pub suite: bool,
    pub limits: &'static [Limit],
    pub cells: &'static [Cell],
}

include!(concat!(env!("OUT_DIR"), "/capabilities.rs"));

impl Capability {
    pub fn cell(&self, language: &str, host: Host) -> Option<&'static Cell> {
        self.cells
            .iter()
            .find(|c| c.language == language && c.host == host)
    }
}

pub fn capability(id: &str) -> Option<&'static Capability> {
    CAPABILITIES.iter().find(|c| c.id == id)
}

pub fn cell(cap_id: &str, language: &str, host: Host) -> Option<&'static Cell> {
    capability(cap_id)?.cell(language, host)
}

/// Refusal sentence when `language` is not supported on `host` for `cap_id`.
pub fn check_capability(cap_id: &str, language: &str, host: Host) -> Result<(), String> {
    let Some(cell) = cell(cap_id, language, host) else {
        return Ok(());
    };
    match cell.status {
        CellStatus::Works => Ok(()),
        CellStatus::Refused { sentence } => Err(sentence.to_owned()),
        CellStatus::Gap { reason, .. } => Err(reason.to_owned()),
    }
}

/// Minimum OS requirement and its refusal sentence for `(language, host)`, if any.
pub fn minimum_os(language: &str, host: Host) -> Option<&'static HostMinimum> {
    HOST_MINIMUMS
        .iter()
        .find(|m| m.language == language && m.host == host)
}

/// Named capability-on-host refusal sentence from `capabilities.toml`.
pub fn host_refusal(id: &str) -> &'static str {
    HOST_REFUSALS
        .iter()
        .find(|r| r.id == id)
        .map(|r| r.sentence)
        .expect("declared host_refusal in capabilities.toml")
}

/// Renders `app-library/abi/src/constants.rs`.
pub fn render_rust_abi_constants() -> String {
    let mut out = String::from(
        "// Generated from app-library/tables/capabilities.toml (P15). Edit the table, never this file.\n\n",
    );
    writeln!(out, "pub const VERSION: u32 = {ABI_VERSION};\n").unwrap();
    writeln!(out, "/// {ABI_SESSION_DOC}").unwrap();
    writeln!(out, "pub const SESSION: u64 = {ABI_SESSION};\n").unwrap();
    out.push_str(
        "/// WebAssembly batch and memory limits derived from `capabilities.toml`.\n/// Native hosts impose no batch or kept-table limit of Exact's own.\npub mod wasm_limit {\n",
    );
    for lim in ABI_WASM_LIMITS {
        writeln!(out, "    /// {}", lim.doc).unwrap();
        writeln!(out, "    pub const {}: usize = {};", lim.name, lim.value).unwrap();
    }
    out.push_str("}\n");
    for (mod_name, rows) in [
        ("export", ABI_EXPORTS),
        ("event", ABI_EVENTS),
        ("work", ABI_WORK),
        ("tag", ABI_VALUE_TAGS),
    ] {
        writeln!(out, "\npub mod {mod_name} {{").unwrap();
        for c in rows {
            if !c.doc.is_empty() {
                writeln!(out, "    /// {}", c.doc).unwrap();
            }
            writeln!(out, "    pub const {}: u8 = {};", c.name, c.value).unwrap();
        }
        out.push_str("}\n");
    }
    for group in ABI_SUB_ENUMS {
        writeln!(out, "\npub mod {} {{", group.rust_mod).unwrap();
        for c in group.items {
            if !c.doc.is_empty() {
                writeln!(out, "    /// {}", c.doc).unwrap();
            }
            writeln!(out, "    pub const {}: u8 = {};", c.name, c.value).unwrap();
        }
        out.push_str("}\n");
    }
    out
}

/// Renders the delimited generated constants block for `app-library/abi/include/exact_library.h`.
pub fn render_c_header_constants() -> String {
    let mut out = String::new();
    writeln!(out, "#define EXACT_LIBRARY_VERSION {ABI_VERSION}").unwrap();
    writeln!(
        out,
        "#define EXACT_SESSION {ABI_SESSION} /* {ABI_SESSION_DOC} */\n"
    )
    .unwrap();
    out.push_str("#ifdef __wasm__\n");
    for lim in ABI_WASM_LIMITS {
        writeln!(
            out,
            "#define {} {} /* {} */",
            lim.c_name, lim.value, lim.doc
        )
        .unwrap();
    }
    out.push_str("#endif\n");
    for rows in [ABI_EXPORTS, ABI_EVENTS, ABI_WORK, ABI_VALUE_TAGS]
        .into_iter()
        .chain(ABI_SUB_ENUMS.iter().map(|g| g.items))
    {
        out.push_str("\nenum {\n");
        for (i, c) in rows.iter().enumerate() {
            let comma = if i + 1 < rows.len() { "," } else { "" };
            if c.doc.is_empty() {
                writeln!(out, "    {} = {}{comma}", c.c_name, c.value).unwrap();
            } else {
                writeln!(out, "    {} = {}{comma} /* {} */", c.c_name, c.value, c.doc).unwrap();
            }
        }
        out.push_str("};\n");
    }
    out
}

/// Renders `app-library/web/abi.mjs`.
pub fn render_js_abi() -> String {
    let mut out = String::from(
        "// Generated from app-library/tables/capabilities.toml (P15). Edit the table, never this file.\n",
    );
    writeln!(out, "export const VERSION = {ABI_VERSION};").unwrap();
    writeln!(out, "export const SESSION = {ABI_SESSION};").unwrap();
    for lim in ABI_WASM_LIMITS {
        writeln!(out, "export const {} = {};", lim.js_name, lim.value).unwrap();
    }
    out.push('\n');
    for (prefix, rows) in [
        ("EXPORT", ABI_EXPORTS),
        ("EVENT", ABI_EVENTS),
        ("WORK", ABI_WORK),
        ("TAG", ABI_VALUE_TAGS),
    ]
    .into_iter()
    .chain(ABI_SUB_ENUMS.iter().map(|g| (g.js_prefix, g.items)))
    {
        for c in rows {
            writeln!(out, "export const {prefix}_{} = {};", c.name, c.value).unwrap();
        }
        out.push('\n');
    }
    // Trim trailing double newline to a single newline.
    while out.ends_with("\n\n") {
        out.pop();
    }
    out
}

/// Renders `app-library/kotlin/src/common/Abi.kt`.
pub fn render_kotlin_abi() -> String {
    let mut out = String::from(
        "// Generated from app-library/tables/capabilities.toml (P15). Edit the table, never this file.\n\
         package exact.app\n\n\
         internal object Abi {\n",
    );
    writeln!(out, "    const val VERSION = {ABI_VERSION}").unwrap();
    writeln!(out, "    const val SESSION = {ABI_SESSION}L").unwrap();
    for lim in ABI_WASM_LIMITS {
        writeln!(out, "    const val {} = {}", lim.kt_name, lim.value).unwrap();
    }
    for (prefix, rows) in [
        ("EXPORT", ABI_EXPORTS),
        ("EVENT", ABI_EVENTS),
        ("WORK", ABI_WORK),
        ("TAG", ABI_VALUE_TAGS),
    ]
    .into_iter()
    .chain(ABI_SUB_ENUMS.iter().map(|g| (g.kt_prefix, g.items)))
    {
        out.push('\n');
        for c in rows {
            writeln!(out, "    const val {prefix}_{} = {}", c.name, c.value).unwrap();
        }
    }
    out.push_str("}\n");
    out
}

/// Renders `app-library/zig/exact_abi.zig` from `capabilities.toml` (P15).
pub fn render_zig_abi() -> String {
    let mut out = String::from(
        "//! Generated from app-library/tables/capabilities.toml (P15). Edit the table, never this file.\n\n",
    );
    writeln!(out, "pub const LIBRARY_VERSION: u32 = {ABI_VERSION};").unwrap();
    writeln!(out, "pub const SESSION: u64 = {ABI_SESSION};").unwrap();
    for lim in ABI_WASM_LIMITS {
        writeln!(
            out,
            "pub const WASM_LIMIT_{}: usize = {};",
            lim.name, lim.value
        )
        .unwrap();
    }
    for (prefix, rows) in [
        ("EXPORT", ABI_EXPORTS),
        ("EVENT", ABI_EVENTS),
        ("WORK", ABI_WORK),
        ("TAG", ABI_VALUE_TAGS),
    ]
    .into_iter()
    .chain(ABI_SUB_ENUMS.iter().map(|g| (g.js_prefix, g.items)))
    {
        out.push('\n');
        for c in rows {
            writeln!(out, "pub const {prefix}_{}: u8 = {};", c.name, c.value).unwrap();
        }
    }
    out
}

/// Renders the delimited generated constants block for `app-library/laser/exact_app.lsr` (P15).
pub fn render_laser_abi_constants() -> String {
    let mut out = String::new();
    writeln!(out, "const EXACT_LIBRARY_VERSION: u32 = {ABI_VERSION}").unwrap();
    writeln!(out, "const EXACT_SESSION: u64 = {ABI_SESSION}").unwrap();
    for rows in [ABI_EXPORTS, ABI_EVENTS, ABI_WORK, ABI_VALUE_TAGS]
        .into_iter()
        .chain(ABI_SUB_ENUMS.iter().map(|g| g.items))
    {
        for c in rows {
            writeln!(out, "const {}: u8 = {}", c.c_name, c.value).unwrap();
        }
    }
    out
}

/// Renders the delimited generated constants block for `app-library/blood/exact_app.blood` (P15).
pub fn render_blood_abi_constants() -> String {
    let mut out = String::new();
    writeln!(out, "pub const EXACT_LIBRARY_VERSION: u32 = {ABI_VERSION}").unwrap();
    writeln!(out, "pub const EXACT_SESSION: u64 = {ABI_SESSION}").unwrap();
    for rows in [ABI_EXPORTS, ABI_EVENTS, ABI_WORK, ABI_VALUE_TAGS]
        .into_iter()
        .chain(ABI_SUB_ENUMS.iter().map(|g| g.items))
    {
        for c in rows {
            writeln!(out, "pub const {}: u8 = {}", c.c_name, c.value).unwrap();
        }
    }
    out
}

/// Renders `app-library/alien/exact_abi.aln`.
pub fn render_alien_abi() -> String {
    let mut exports = vec!["ABI_VERSION".to_owned(), "ABI_SESSION".to_owned()];
    let mut defs = String::new();
    writeln!(defs, "  (def ABI_VERSION () -> i64 {ABI_VERSION})").unwrap();
    writeln!(defs, "  (def ABI_SESSION () -> i64 {ABI_SESSION})").unwrap();
    for lim in ABI_WASM_LIMITS {
        let name = format!("WASM_LIMIT_{}", lim.name);
        exports.push(name.clone());
        writeln!(defs, "  (def {name} () -> i64 {})", lim.value).unwrap();
    }
    for (prefix, rows) in [
        ("EXPORT", ABI_EXPORTS),
        ("EVENT", ABI_EVENTS),
        ("WORK", ABI_WORK),
        ("TAG", ABI_VALUE_TAGS),
    ]
    .into_iter()
    .chain(ABI_SUB_ENUMS.iter().map(|g| (g.js_prefix, g.items)))
    {
        defs.push('\n');
        for c in rows {
            let name = format!("{prefix}_{}", c.name);
            exports.push(name.clone());
            writeln!(defs, "  (def {name} () -> i64 {})", c.value).unwrap();
        }
    }
    let mut out = String::from(
        ";; Generated from app-library/tables/capabilities.toml (P15). Edit the table, never this file.\n\
         (module exact_abi\n  (export",
    );
    for (i, name) in exports.iter().enumerate() {
        if i % 5 == 0 {
            out.push_str("\n    ");
        } else {
            out.push(' ');
        }
        out.push_str(name);
    }
    out.push_str(")\n\n");
    out.push_str(&defs);
    out.push_str(")\n");
    out
}

/// Renders `app-library/CAPABILITIES.md`, the matrix page included by the guides.
pub fn render_matrix_markdown() -> String {
    let mut out = String::from(
        "<!-- Generated from app-library/tables/capabilities.toml (P15). Edit the table, never this file. -->\n\n\
         # App code capabilities\n\n\
         What app code beside `app.contract` can do across languages and hosts. TypeScript (`app.ts`) sets the floor for compiled code and never its limit: native compiled code can do what the host permits, and places where ordinary `app.ts` lacks a capability are recorded as gaps.\n\n\
         ## Capabilities\n\n\
         | Capability | What it does | Grant | Limits |\n\
         | --- | --- | --- | --- |\n",
    );
    for cap in CAPABILITIES {
        let limits = if cap.limits.is_empty() {
            "none".to_owned()
        } else {
            cap.limits
                .iter()
                .map(|l| format!("**{}:** {}", l.name, l.reason))
                .collect::<Vec<_>>()
                .join(" ")
        };
        writeln!(
            out,
            "| {} | {} | `{}` | {} |",
            cap.name, cap.summary, cap.grant, limits
        )
        .unwrap();
    }

    out.push_str(
        "\n## WebAssembly memory limits\n\nNative hosts impose no batch size, record count, or kept-table limit of Exact's own; tables are limited only by IBSL v1's 32-bit offsets (4 GiB) and host memory.\n\n| Limit | Value | Reason |\n| --- | --- | --- |\n",
    );
    for lim in ABI_WASM_LIMITS {
        writeln!(out, "| `{}` | {} | {} |", lim.c_name, lim.value, lim.reason).unwrap();
    }

    out.push_str("\n## Hosts and languages\n");
    for cap in CAPABILITIES {
        writeln!(out, "\n### {}\n", cap.name).unwrap();
        write!(out, "| Language |").unwrap();
        for host in Host::ALL {
            write!(out, " {} |", host.label()).unwrap();
        }
        out.push_str("\n| --- |");
        for _ in Host::ALL {
            out.push_str(" --- |");
        }
        out.push('\n');
        for lang in LANGUAGES {
            write!(out, "| {} (`{}`) |", lang.label, lang.file).unwrap();
            for &host in Host::ALL {
                let cell = cap.cell(lang.id, host).expect("validated cell");
                let text = match cell.status {
                    CellStatus::Works => "Works".to_owned(),
                    CellStatus::Gap { date, .. } => format!("Gap ({date})"),
                    CellStatus::Refused { .. } => "Refused".to_owned(),
                };
                write!(out, " {text} |").unwrap();
            }
            out.push('\n');
        }
        let gaps: Vec<_> = LANGUAGES
            .iter()
            .flat_map(|lang| {
                Host::ALL.iter().filter_map(move |&host| {
                    let cell = cap.cell(lang.id, host)?;
                    match cell.status {
                        CellStatus::Gap { date, reason } => {
                            Some((lang.file, host.label(), date, reason))
                        }
                        _ => None,
                    }
                })
            })
            .collect();
        if !gaps.is_empty() {
            out.push_str("\n**Gaps**\n\n");
            for (file, host, date, reason) in gaps {
                writeln!(out, "- `{file}` on {host} ({date}): {reason}").unwrap();
            }
        }
    }

    if !HOST_MINIMUMS.is_empty() {
        out.push_str("\n## Minimum OS requirements\n\n| Language | Host | Minimum | Refusal |\n| --- | --- | --- | --- |\n");
        for m in HOST_MINIMUMS {
            let file = LANGUAGES
                .iter()
                .find(|l| l.id == m.language)
                .map_or(m.language, |l| l.file);
            writeln!(
                out,
                "| `{file}` | {} | {} | {} |",
                m.host.label(),
                m.version,
                m.refusal
            )
            .unwrap();
        }
    }

    out
}

/// Replaces the delimited generated section between `begin` and `end` markers inside `text`.
pub fn replace_generated_block(
    text: &str,
    begin: &str,
    end: &str,
    generated: &str,
) -> Result<String, String> {
    let Some(start) = text.find(begin) else {
        return Err(format!("missing marker `{begin}`"));
    };
    let after_begin = start + begin.len();
    let Some(rel_end) = text[after_begin..].find(end) else {
        return Err(format!("missing marker `{end}`"));
    };
    let end_idx = after_begin + rel_end;
    let mut out = String::with_capacity(text.len() + generated.len());
    out.push_str(&text[..after_begin]);
    out.push('\n');
    out.push_str(generated);
    if !generated.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(&text[end_idx..]);
    Ok(out)
}
