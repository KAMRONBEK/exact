//! Alien v0.1.1 compiler discovery, exact version pinning, checking, and cross-compilation for
//! `app.aln` across hostless tests, macOS, iOS, Android (arm64 / x86-64), Linux, and plain
//! WebAssembly (`wasm32-unknown-unknown`) (LLP 1279 D2, D5, D6).

use crate::{
    apple_target, apple_triple, c::find_unix_cc, code_config, codegen::ContractPlans,
    codegen_alien, direct, direct_alien, env_value, run, write_changed, write_depfile, Built,
    CrateType, Language, Package,
};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

/// Exact Alien compiler version accepted by this Exact release (LLP 1279 D6).
pub const REQUIRED_ALIEN_VERSION: &str = "0.1.1";

/// Finds the installed Alien compiler and verifies it is exactly [`REQUIRED_ALIEN_VERSION`].
/// Never downloads a compiler automatically.
pub fn find_alien(env: &[(&str, &str)]) -> Result<PathBuf, String> {
    let env_override = env_value(env, "EXACT_ALIEN")
        .map(str::to_owned)
        .or_else(|| std::env::var("EXACT_ALIEN").ok());
    let mut candidates = Vec::new();
    if let Some(p) = env_override.filter(|s| !s.is_empty()) {
        candidates.push(PathBuf::from(p));
    } else {
        candidates.push(PathBuf::from("alien"));
        if let Ok(home) = std::env::var("HOME") {
            let h = PathBuf::from(home);
            candidates.push(h.join(".alien/bin/alien"));
            candidates.push(h.join(".local/bin/alien"));
        }
    }

    let mut found_wrong: Option<(String, PathBuf)> = None;
    for cand in candidates {
        if cand.components().count() > 1 && !cand.is_file() {
            continue;
        }
        let out = {
            let mut attempt = Command::new(&cand).arg("--version").output();
            if let Err(ref e) = attempt {
                if e.kind() == std::io::ErrorKind::ExecutableFileBusy {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                    attempt = Command::new(&cand).arg("--version").output();
                }
            }
            let Ok(out) = attempt else {
                continue;
            };
            out
        };
        if !out.status.success() {
            continue;
        }
        let line = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        let ver = parse_alien_version(&line);
        if ver == REQUIRED_ALIEN_VERSION {
            return Ok(cand);
        }
        if found_wrong.is_none() {
            found_wrong = Some((ver.to_owned(), cand));
        }
    }

    if let Some((found, path)) = found_wrong {
        return Err(format!(
            "Exact requires Alien {REQUIRED_ALIEN_VERSION} to compile app.aln, found Alien {found} at {}; install Alien {REQUIRED_ALIEN_VERSION} or set EXACT_ALIEN.",
            path.display()
        ));
    }
    Err(format!(
        "Compiling app.aln requires Alien {REQUIRED_ALIEN_VERSION}; install Alien {REQUIRED_ALIEN_VERSION} and place `alien` on PATH or set EXACT_ALIEN."
    ))
}

fn parse_alien_version(stdout: &str) -> &str {
    let first = stdout.lines().next().unwrap_or("").trim();
    let rest = first
        .strip_prefix("alien ")
        .unwrap_or(first)
        .split_whitespace()
        .next()
        .unwrap_or(first);
    rest.strip_prefix('v').unwrap_or(rest)
}

/// Finds Alien's installed stdlib `lib/` directory beside the compiler binary, if present.
fn alien_stdlib_dir(alien_bin: &Path) -> Option<PathBuf> {
    let canon = alien_bin
        .canonicalize()
        .unwrap_or_else(|_| alien_bin.to_path_buf());
    let bin_dir = canon.parent()?;
    let root = bin_dir.parent()?;
    let lib = root.join("lib");
    lib.is_dir().then_some(lib)
}

/// Lists top-level module names shipped in Alien's standard library (`lib/`).
fn alien_stdlib_modules(alien_bin: &Path) -> BTreeSet<String> {
    let mut mods = BTreeSet::new();
    let Some(lib_dir) = alien_stdlib_dir(alien_bin) else {
        return mods;
    };
    if let Ok(entries) = fs::read_dir(&lib_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("aln") {
                if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                    mods.insert(stem.to_ascii_lowercase());
                }
            } else if p.is_dir() {
                if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
                    mods.insert(name.to_ascii_lowercase());
                }
            }
        }
    }
    mods
}

/// Extracts the declared `(module <name> ...)` name from an Alien helper file, if present.
fn declared_module_name(text: &str) -> Option<String> {
    for raw in text.lines() {
        let line = raw.split(';').next().unwrap_or("").trim();
        if let Some(rest) = line.strip_prefix("(module") {
            if rest.starts_with(char::is_whitespace) {
                let tok = rest
                    .trim_start()
                    .split(|c: char| c.is_whitespace() || c == '(' || c == ')')
                    .next()
                    .unwrap_or("");
                if !tok.is_empty() {
                    return Some(tok.to_owned());
                }
            }
        }
    }
    None
}

fn validate_helper_aln(
    src: &Path,
    body: &str,
    stdlib_mods: &BTreeSet<String>,
    seen_names: &mut std::collections::BTreeMap<String, PathBuf>,
) -> Result<String, String> {
    let fname = src
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| format!("invalid Alien helper filename: {}", src.display()))?;
    let stem = src
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let declared = declared_module_name(body).map(|m| m.to_ascii_lowercase());
    for mod_name in std::iter::once(stem.as_str()).chain(declared.as_deref()) {
        if mod_name.starts_with("exact_") {
            return Err(format!(
                "Alien helper `{fname}` uses reserved Exact module name `{mod_name}`; rename it so it does not start with `exact_`."
            ));
        }
        if stdlib_mods.contains(mod_name) {
            return Err(format!(
                "Alien helper `{fname}` collides with Alien standard library module `{mod_name}`; rename the helper module."
            ));
        }
    }
    let canon = src.canonicalize().unwrap_or_else(|_| src.to_path_buf());
    let key = fname.to_ascii_lowercase();
    if let Some(prev) = seen_names.get(&key) {
        if prev != &canon {
            return Err(format!(
                "duplicate Alien helper file `{fname}` ({} and {}).",
                prev.display(),
                canon.display()
            ));
        }
    } else {
        seen_names.insert(key, canon);
    }
    Ok(fname.to_owned())
}

const WRAPPER_HEADER_LINES: usize = 2;

fn is_alien_ident_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'?' | b'!' | b'+' | b'*' | b'/')
}

fn find_def_line(app_aln_text: &str, sym_lower: &str) -> Option<usize> {
    for (idx, raw) in app_aln_text.lines().enumerate() {
        let code = raw.split(';').next().unwrap_or("").trim_start();
        for kw in ["(def ", "(def- ", "(defmacro ", "(struct ", "(data "] {
            if let Some(after_kw) = code.strip_prefix(kw) {
                let rest = after_kw.trim_start();
                let rest = rest.strip_prefix('(').unwrap_or(rest);
                let name = rest
                    .split(|c: char| c.is_whitespace() || c == '(' || c == ')')
                    .next()
                    .unwrap_or("");
                if name.eq_ignore_ascii_case(sym_lower) {
                    return Some(idx + 1);
                }
            }
        }
    }
    None
}

fn find_ident_line(app_aln_text: &str, sym_lower: &str) -> Option<(usize, usize)> {
    for (idx, raw) in app_aln_text.lines().enumerate() {
        let code = raw.split(';').next().unwrap_or("");
        let lower = code.to_ascii_lowercase();
        let bytes = lower.as_bytes();
        let mut start = 0usize;
        while let Some(rel) = lower[start..].find(sym_lower) {
            let pos = start + rel;
            let end = pos + sym_lower.len();
            let left_ok = pos == 0 || !is_alien_ident_char(bytes[pos - 1]);
            let right_ok = end == bytes.len() || !is_alien_ident_char(bytes[end]);
            if left_ok && right_ok {
                return Some((idx + 1, pos + 1));
            }
            start = pos + 1;
        }
    }
    None
}

pub(crate) fn rewrite_alien_diagnostic(raw: &str, app_aln_text: &str, stage_dir: &Path) -> String {
    let stage_prefix = format!("{}/", stage_dir.display());
    let wrapper_path = format!("{stage_prefix}exact_user_app.aln:");
    let mut out_lines: Vec<String> = Vec::new();
    let mut shift_next_gutter = false;

    for orig_line in raw.lines() {
        let mut line = orig_line.to_owned();

        // 1. Shift compiler file:line:col locations referencing staged exact_user_app.aln.
        let mut hit_wrapper_span = false;
        for needle in [&wrapper_path, "exact_user_app.aln:"] {
            while let Some(pos) = line.find(needle) {
                let after = &line[pos + needle.len()..];
                let digits_len = after.bytes().take_while(|b| b.is_ascii_digit()).count();
                if digits_len > 0 {
                    let line_no: usize = after[..digits_len].parse().unwrap_or(1);
                    let shifted = line_no.saturating_sub(WRAPPER_HEADER_LINES).max(1);
                    line = format!("{}app.aln:{shifted}{}", &line[..pos], &after[digits_len..]);
                    hit_wrapper_span = true;
                } else {
                    line = format!("{}app.aln:{}", &line[..pos], after);
                }
            }
        }

        // 2. Shift source snippet gutter lines (`  4 | ...`) right after a wrapper span.
        if !hit_wrapper_span && shift_next_gutter {
            let trimmed = line.trim_start();
            let digits_len = trimmed.bytes().take_while(|b| b.is_ascii_digit()).count();
            if digits_len > 0 && trimmed[digits_len..].starts_with(" | ") {
                if let Ok(line_no) = trimmed[..digits_len].parse::<usize>() {
                    let shifted = line_no.saturating_sub(WRAPPER_HEADER_LINES).max(1);
                    let lead = &line[..line.len() - trimmed.len()];
                    line = format!("{lead}{shifted}{}", &trimmed[digits_len..]);
                }
            } else if !trimmed.starts_with('|') && !trimmed.is_empty() {
                shift_next_gutter = false;
            }
        }
        if hit_wrapper_span {
            shift_next_gutter = true;
        }

        // 3. Rewrite `exact_user_app/<fn>` to `app.aln:<line> (<fn>)`.
        while let Some(pos) = line.find("exact_user_app/") {
            let after = &line[pos + "exact_user_app/".len()..];
            let sym_len = after
                .bytes()
                .take_while(|&b| is_alien_ident_char(b) && b != b'/')
                .count();
            let sym = &after[..sym_len];
            let repl = if !sym.is_empty() {
                if let Some(lno) = find_def_line(app_aln_text, &sym.to_ascii_lowercase()) {
                    format!("app.aln:{lno} ({sym})")
                } else {
                    format!("app.aln ({sym})")
                }
            } else {
                "app.aln".to_owned()
            };
            line = format!("{}{repl}{}", &line[..pos], &after[sym_len..]);
        }

        // 3b. When the compiler reports `Unbound variable: <sym>` with no file/line, locate it in app.aln.
        if !hit_wrapper_span && !line.contains("app.aln:") {
            if let Some(pos) = line.find("Unbound variable: ") {
                let sym = line[pos + "Unbound variable: ".len()..]
                    .split(|c: char| c.is_whitespace() || c == ')' || c == ',')
                    .next()
                    .unwrap_or("");
                if !sym.is_empty() {
                    if let Some((lno, col)) =
                        find_ident_line(app_aln_text, &sym.to_ascii_lowercase())
                    {
                        line = format!("{}app.aln:{lno}:{col}: {}", &line[..pos], &line[pos..]);
                    }
                }
            }
        }

        // 4. Strip internal stage dir prefix from sibling helper paths and hide any leftover wrapper name.
        line = line.replace(&stage_prefix, "");
        line = line.replace("exact_user_app.aln", "app.aln");
        line = line.replace("exact_user_app", "app.aln");
        out_lines.push(line);
    }

    let mut out = out_lines.join("\n");
    if raw.ends_with('\n') {
        out.push('\n');
    }
    out
}

/// Maps an Exact target triple to Alien v0.1.1's `--target` triple.
pub(crate) fn alien_target(target: &str) -> Result<&'static str, String> {
    match target {
        "aarch64-apple-darwin" => Ok("aarch64-apple-darwin"),
        "aarch64-apple-ios" => Ok("aarch64-apple-ios"),
        "aarch64-apple-ios-sim" => Ok("aarch64-apple-ios-sim"),
        "aarch64-linux-android" => Ok("aarch64-linux-android"),
        "x86_64-linux-android" => Ok("x86-64-linux-android"),
        "x86_64-unknown-linux-gnu" | "x86_64-unknown-linux-musl" => Ok("x86-64-linux"),
        "aarch64-unknown-linux-gnu" | "aarch64-unknown-linux-musl" => Ok("aarch64-linux"),
        t if t.starts_with("wasm32") => Ok("wasm32-unknown-unknown"),
        t if t.contains("watchos") => Err(
            "Alien 0.1.1 has no watchOS target; remove app.aln or use app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.swift on watchOS."
                .into(),
        ),
        t if t.contains("armv7") && t.contains("android") => Err(
            "Alien 0.1.1 does not support 32-bit ARM Android (armv7-linux-androideabi); build for arm64-v8a or x86_64."
                .into(),
        ),
        t if t.contains("windows") => Err(
            "Alien 0.1.1 publishes no Windows host compiler binary (its unreleased cross-built alien.exe rejects --lib); remove app.aln on Windows or use another language."
                .into(),
        ),
        other => Err(format!(
            "Alien {REQUIRED_ALIEN_VERSION} app code does not support target `{other}`."
        )),
    }
}

/// Validates that a standalone Alien Wasm32 module imports ONLY `("env", "read")` and/or
/// `("env", "wake")`, and rewrites the import module name in section 2 from `"env"` to `"exact"`
/// so Exact's `check_plain_wasm` and `carrier.mjs` accept the module unchanged (LLP 1279 D2).
pub fn rewrite_wasm_exact_imports(wasm: &[u8]) -> Result<Vec<u8>, String> {
    if wasm.len() < 8 || &wasm[..8] != b"\0asm\x01\0\0\0" {
        return Err("Alien Wasm32 output is not a valid WebAssembly binary.".into());
    }
    let mut out = Vec::with_capacity(wasm.len() + 16);
    out.extend_from_slice(&wasm[..8]);
    let mut pos = 8usize;

    while pos < wasm.len() {
        let sid = wasm[pos];
        pos += 1;
        let (slen, next_pos) = read_uleb(wasm, pos)?;
        let end = next_pos
            .checked_add(slen as usize)
            .filter(|&e| e <= wasm.len())
            .ok_or_else(|| format!("truncated Wasm section {sid}"))?;
        let payload = &wasm[next_pos..end];
        if sid == 2 {
            let rewritten = rewrite_import_section(payload)?;
            out.push(2);
            write_uleb(&mut out, rewritten.len() as u32);
            out.extend_from_slice(&rewritten);
        } else {
            out.push(sid);
            write_uleb(&mut out, slen);
            out.extend_from_slice(payload);
        }
        pos = end;
    }
    Ok(out)
}

fn rewrite_import_section(payload: &[u8]) -> Result<Vec<u8>, String> {
    let (count, mut pos) = read_uleb(payload, 0)?;
    let mut out = Vec::with_capacity(payload.len() + (count as usize) * 2);
    write_uleb(&mut out, count);

    for _ in 0..count {
        let (mod_len, p1) = read_uleb(payload, pos)?;
        let mod_end = p1
            .checked_add(mod_len as usize)
            .filter(|&e| e <= payload.len())
            .ok_or("truncated Wasm import module name")?;
        let mod_name = std::str::from_utf8(&payload[p1..mod_end])
            .map_err(|_| "invalid UTF-8 in Wasm import module name")?;

        let (name_len, p2) = read_uleb(payload, mod_end)?;
        let name_end = p2
            .checked_add(name_len as usize)
            .filter(|&e| e <= payload.len())
            .ok_or("truncated Wasm import field name")?;
        let field_name = std::str::from_utf8(&payload[p2..name_end])
            .map_err(|_| "invalid UTF-8 in Wasm import field name")?;

        if name_end >= payload.len() {
            return Err("truncated Wasm import descriptor".into());
        }
        let desc_start = name_end;
        let kind = payload[desc_start];
        let desc_end = skip_import_desc(payload, desc_start + 1, kind)?;

        let allowed = (mod_name == "env" || mod_name == "exact")
            && (field_name == "read" || field_name == "wake")
            && kind == 0;
        if !allowed {
            return Err(format!(
                "app.aln on the web cannot import `{mod_name}.{field_name}`; only Exact host functions `exact.read` and `exact.wake` are permitted."
            ));
        }

        write_uleb(&mut out, 5);
        out.extend_from_slice(b"exact");
        write_uleb(&mut out, field_name.len() as u32);
        out.extend_from_slice(field_name.as_bytes());
        out.extend_from_slice(&payload[desc_start..desc_end]);
        pos = desc_end;
    }

    if pos != payload.len() {
        return Err("trailing bytes in Wasm import section".into());
    }
    Ok(out)
}

fn skip_import_desc(b: &[u8], pos: usize, kind: u8) -> Result<usize, String> {
    match kind {
        0 => {
            let (_, p) = read_uleb(b, pos)?;
            Ok(p)
        }
        1 => {
            if pos >= b.len() {
                return Err("truncated Wasm table import".into());
            }
            skip_limits(b, pos + 1)
        }
        2 => skip_limits(b, pos),
        3 => {
            if pos + 2 > b.len() {
                return Err("truncated Wasm global import".into());
            }
            Ok(pos + 2)
        }
        other => Err(format!("unsupported Wasm import kind {other}")),
    }
}

fn skip_limits(b: &[u8], pos: usize) -> Result<usize, String> {
    if pos >= b.len() {
        return Err("truncated Wasm limits".into());
    }
    let flags = b[pos];
    let (_, p1) = read_uleb(b, pos + 1)?;
    if flags & 1 != 0 {
        let (_, p2) = read_uleb(b, p1)?;
        Ok(p2)
    } else {
        Ok(p1)
    }
}

fn read_uleb(b: &[u8], mut pos: usize) -> Result<(u32, usize), String> {
    let mut val = 0u32;
    let mut shift = 0u32;
    loop {
        let byte = *b.get(pos).ok_or("unexpected EOF in Wasm LEB128")?;
        pos += 1;
        val |= u32::from(byte & 0x7f)
            .checked_shl(shift)
            .ok_or("Wasm LEB128 overflow")?;
        if byte & 0x80 == 0 {
            return Ok((val, pos));
        }
        shift += 7;
        if shift >= 35 {
            return Err("Wasm LEB128 too long".into());
        }
    }
}

fn write_uleb(out: &mut Vec<u8>, mut val: u32) {
    loop {
        let mut byte = (val & 0x7f) as u8;
        val >>= 7;
        if val != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if val == 0 {
            break;
        }
    }
}

/// Renders combined generated Alien sources for caching digests on web and hostless tests.
pub fn alien_types_source(app: &Path, plans: &ContractPlans) -> Result<String, String> {
    let g = render_alien_all(app, plans)?;
    let used = crate::codegen_packages::used_packages(app, Some(plans));
    let packages_aln = crate::codegen_alien_packages::render_packages_alien(&used)?;
    Ok(format!(
        "{}\n;; --- PACKAGES ---\n{}\n;; --- ENTRY NATIVE ---\n{}\n;; --- ENTRY WASM ---\n{}\n/* --- BRIDGE --- */\n{}",
        g.types_aln, packages_aln, g.entry_native_aln, g.entry_wasm_aln, g.bridge_c
    ))
}

fn render_alien_all(
    app: &Path,
    plans: &ContractPlans,
) -> Result<codegen_alien::GeneratedAlien, String> {
    let aln_path = app.join(Language::Alien.file_name());
    let text = fs::read_to_string(&aln_path).map_err(|e| format!("{}: {e}", aln_path.display()))?;
    let decl = direct_alien::parse_alien_export_header(&text)?;
    let hooks = direct_alien::scan_alien_hooks(&text);
    let direct_surface = direct::inspect_lang(app, Language::Alien)?;
    codegen_alien::generate_alien_files(plans, &decl, &direct_surface, &hooks)
}

fn wrap_user_app_module(raw_app_aln: &str, exports: &[String]) -> String {
    let body = raw_app_aln.strip_prefix('\u{feff}').unwrap_or(raw_app_aln);
    format!(
        "(module exact_user_app\n  (export {})\n{body}\n)\n",
        exports.join(" ")
    )
}

struct PreparedAlien {
    stage_dir: PathBuf,
    app_aln_text: String,
    entry_aln: PathBuf,
    bridge_c: PathBuf,
    c_sources: Vec<PathBuf>,
    c_includes: Vec<PathBuf>,
    alien_flags: Vec<String>,
    lib_dirs: Vec<PathBuf>,
    archives: Vec<PathBuf>,
    link_flags: Vec<String>,
    watched: Vec<PathBuf>,
}

impl Package<'_> {
    fn prepare_alien_stage(
        &self,
        alien: &Path,
        stage_dir: &Path,
        cfg: &code_config::CodeConfig,
        is_wasm: bool,
    ) -> Result<PreparedAlien, String> {
        let plans = self.plans.ok_or_else(|| {
            "app.aln requires compiled Contract plans for exact_types.aln.".to_owned()
        })?;
        fs::create_dir_all(stage_dir).map_err(|e| format!("{}: {e}", stage_dir.display()))?;

        let gen = render_alien_all(self.app, plans)?;
        let sdk_dir = self.root.join("app-library/alien");
        let stdlib_mods = alien_stdlib_modules(alien);
        let mut staged_files: BTreeSet<String> = BTreeSet::new();
        let mut stage_write = |fname: &str, contents: &str| -> Result<PathBuf, String> {
            staged_files.insert(fname.to_owned());
            let dst = stage_dir.join(fname);
            write_changed(&dst, contents)?;
            Ok(dst)
        };

        let plat_src = if is_wasm {
            sdk_dir.join("exact_plat_wasm.aln")
        } else {
            sdk_dir.join("exact_plat_native.aln")
        };
        let plat_text =
            fs::read_to_string(&plat_src).map_err(|e| format!("{}: {e}", plat_src.display()))?;
        stage_write("exact_plat.aln", &plat_text)?;

        for name in [
            "exact_abi.aln",
            "exact_pv.aln",
            "exact_slab.aln",
            "exact_json.aln",
            "exact_app.aln",
            "exact_rt.aln",
            "exact_net.aln",
            "exact_svc.aln",
            "exact_step.aln",
            "exact_turn.aln",
        ] {
            let p = sdk_dir.join(name);
            let txt = fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
            stage_write(name, &txt)?;
        }

        stage_write("exact_types.aln", &gen.types_aln)?;
        let used_pkgs = crate::codegen_packages::used_packages(self.app, Some(plans));
        let packages_aln = crate::codegen_alien_packages::render_packages_alien(&used_pkgs)?;
        stage_write("exact_packages.aln", &packages_aln)?;
        let entry_aln = stage_write(
            "exact_entry.aln",
            if is_wasm {
                &gen.entry_wasm_aln
            } else {
                &gen.entry_native_aln
            },
        )?;
        let bridge_c = stage_write("exact_alien_bridge.c", &gen.bridge_c)?;

        let mut watched = Vec::new();
        let app_aln = self.app.join("app.aln");
        let app_text =
            fs::read_to_string(&app_aln).map_err(|e| format!("{}: {e}", app_aln.display()))?;
        let wrapped = wrap_user_app_module(&app_text, &gen.user_exports);
        stage_write("exact_user_app.aln", &wrapped)?;
        watched.push(app_aln.canonicalize().unwrap_or(app_aln));

        let mut seen_helpers = std::collections::BTreeMap::new();
        // Copy sibling `.aln` files from the app folder so `(import helper)` works directly.
        if let Ok(entries) = fs::read_dir(self.app) {
            let mut siblings: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.is_file()
                        && p.extension().and_then(|s| s.to_str()) == Some("aln")
                        && p.file_name().and_then(|s| s.to_str()) != Some("app.aln")
                })
                .collect();
            siblings.sort();
            for p in siblings {
                let body = fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
                let fname = validate_helper_aln(&p, &body, &stdlib_mods, &mut seen_helpers)?;
                stage_write(&fname, &body)?;
                watched.push(p.canonicalize().unwrap_or(p));
            }
        }

        let mut c_sources = Vec::new();
        let mut lib_dirs = vec![stage_dir.to_path_buf()];
        for src in &cfg.sources {
            let ext = src.extension().and_then(|s| s.to_str()).unwrap_or("");
            if ext == "aln" {
                let body =
                    fs::read_to_string(src).map_err(|e| format!("{}: {e}", src.display()))?;
                let fname = validate_helper_aln(src, &body, &stdlib_mods, &mut seen_helpers)?;
                stage_write(&fname, &body)?;
            } else if ext == "c" {
                if is_wasm {
                    return Err(format!(
                        "app.json: C source `{}` in `code.alien.sources` is not supported on the web.",
                        src.display()
                    ));
                }
                c_sources.push(src.clone());
            }
            watched.push(src.canonicalize().unwrap_or_else(|_| src.clone()));
        }

        // Remove any stale files left in stage_dir from prior builds so deleted helpers cannot import.
        if let Ok(entries) = fs::read_dir(stage_dir) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let keep = name
                    .to_str()
                    .map(|s| staged_files.contains(s))
                    .unwrap_or(false);
                if !keep {
                    let p = entry.path();
                    if p.is_dir() {
                        let _ = fs::remove_dir_all(&p);
                    } else {
                        let _ = fs::remove_file(&p);
                    }
                }
            }
        }

        let is_apple = self.target.contains("-apple-");
        let mut archives = Vec::new();
        let mut link_flags = Vec::new();
        for dep in &cfg.libraries {
            match dep {
                code_config::LibraryDep::Named { path, .. } => {
                    let dir = if path.is_dir() {
                        path.clone()
                    } else {
                        path.parent().unwrap_or(path).to_path_buf()
                    };
                    if !lib_dirs.contains(&dir) {
                        lib_dirs.push(dir);
                    }
                }
                code_config::LibraryDep::Archive(p) => {
                    if is_wasm {
                        return Err(format!(
                            "app.json: archive `{}` in `code.alien.libraries` is not supported on the web.",
                            p.display()
                        ));
                    }
                    archives.push(p.clone());
                }
                code_config::LibraryDep::Framework(fw) => {
                    if !is_apple {
                        return Err(format!(
                            "app.json: framework `{fw}.framework` in `code.alien.libraries` is only supported on Apple targets."
                        ));
                    }
                    link_flags.push("-framework".into());
                    link_flags.push(fw.clone());
                }
                code_config::LibraryDep::System(sys) => {
                    if is_wasm {
                        return Err(format!(
                            "app.json: system library `{sys}` in `code.alien.libraries` is not supported on the web."
                        ));
                    }
                    link_flags.push(format!("-l{sys}"));
                }
            }
        }

        Ok(PreparedAlien {
            stage_dir: stage_dir.to_path_buf(),
            app_aln_text: app_text,
            entry_aln,
            bridge_c,
            c_sources,
            c_includes: cfg.includes.clone(),
            alien_flags: cfg.flags.clone(),
            lib_dirs,
            archives,
            link_flags,
            watched,
        })
    }

    pub(crate) fn check_alien(&self, _source: &Path) -> Result<(), String> {
        let alien = find_alien(self.env)?;
        let atarget = alien_target(self.target)?;
        let is_wasm = self.target.starts_with("wasm32");
        let check_dir = self.work.join("alien").join(self.target).join("check");
        let stage_dir = check_dir.join("stage");
        let cfg = code_config::load(self.app, "alien", self.target)?;
        let prep = self.prepare_alien_stage(&alien, &stage_dir, &cfg, is_wasm)?;
        let out_obj = check_dir.join(if is_wasm { "check.wasm" } else { "check.o" });
        self.run_alien_compile(&alien, atarget, is_wasm, false, &prep, &out_obj)?;
        if is_wasm {
            let raw = fs::read(&out_obj).map_err(|e| format!("read {}: {e}", out_obj.display()))?;
            rewrite_wasm_exact_imports(&raw)?;
        }
        Ok(())
    }

    pub(crate) fn build_alien(&self, _source: &Path, release: bool) -> Result<Built, String> {
        let alien = find_alien(self.env)?;
        let atarget = alien_target(self.target)?;
        let is_wasm = self.target.starts_with("wasm32");
        let profile = if release { "release" } else { "debug" };
        let out_dir = self.work.join("alien").join(self.target).join(profile);
        let stage_dir = out_dir.join("stage");
        fs::create_dir_all(&out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;

        let cfg = code_config::load(self.app, "alien", self.target)?;
        let prep = self.prepare_alien_stage(&alien, &stage_dir, &cfg, is_wasm)?;
        let library = out_dir.join(self.crate_type.artifact(self.target));

        if is_wasm {
            let raw_wasm = out_dir.join("raw.wasm");
            self.run_alien_compile(&alien, atarget, true, release, &prep, &raw_wasm)?;
            let raw_bytes =
                fs::read(&raw_wasm).map_err(|e| format!("read {}: {e}", raw_wasm.display()))?;
            let patched = rewrite_wasm_exact_imports(&raw_bytes)?;
            fs::write(&library, &patched)
                .map_err(|e| format!("write {}: {e}", library.display()))?;
        } else {
            let alien_obj = out_dir.join("alien_app.o");
            self.run_alien_compile(&alien, atarget, false, release, &prep, &alien_obj)?;

            // Compile exact_alien_bridge.c + any user C sources from code.alien.sources.
            let bridge_obj = out_dir.join("exact_alien_bridge.o");
            self.compile_alien_c_unit(&prep.bridge_c, &bridge_obj, release, &prep)?;
            let mut objects = vec![alien_obj, bridge_obj];
            for (idx, csrc) in prep.c_sources.iter().enumerate() {
                let obj = out_dir.join(format!("user_{idx}.o"));
                self.compile_alien_c_unit(csrc, &obj, release, &prep)?;
                objects.push(obj);
            }

            match self.crate_type {
                CrateType::StaticLib => {
                    self.archive_alien_staticlib(&objects, &prep.archives, &library)?;
                }
                CrateType::Cdylib => {
                    self.link_alien_cdylib(
                        &objects,
                        &prep.archives,
                        &prep.link_flags,
                        &library,
                        release,
                    )?;
                }
            }
        }

        let mut watched = BTreeSet::new();
        for p in prep.watched {
            watched.insert(p);
        }
        for w in &cfg.watch {
            watched.insert(w.clone());
        }
        if let Some(plans) = self.plans {
            for cf in &plans.contract_files {
                watched.insert(cf.clone());
            }
        }
        let files: Vec<PathBuf> = watched.into_iter().collect();
        write_depfile(&library, files.iter().map(PathBuf::as_path))?;
        Ok(Built {
            library,
            files,
            link_flags: prep.link_flags,
            frameworks: Vec::new(),
            resource_bundles: Vec::new(),
        })
    }

    fn run_alien_compile(
        &self,
        alien: &Path,
        atarget: &str,
        is_wasm: bool,
        release: bool,
        prep: &PreparedAlien,
        out_obj: &Path,
    ) -> Result<(), String> {
        let mut cmd = Command::new(alien);
        cmd.args(["--target", atarget, "--lib"]);
        if release {
            cmd.arg("-O2");
        } else {
            cmd.arg("-O1");
        }
        if is_wasm {
            cmd.args([
                "--wasm-no-eh",
                "--wasm-no-simd",
                "--wasm-no-tail-call",
                "--wasm-compact",
                "--wasm-strip",
            ]);
        } else {
            cmd.args([
                "--hidden",
                "--lib-prefix",
                "exact_alien_",
                "--function-sections",
            ]);
            if atarget == "aarch64-apple-darwin" {
                let min = env_value(self.env, "MACOSX_DEPLOYMENT_TARGET").unwrap_or("14.0");
                cmd.args(["--minos", min]);
            } else if atarget == "aarch64-apple-ios" || atarget == "aarch64-apple-ios-sim" {
                let min = env_value(self.env, "IPHONEOS_DEPLOYMENT_TARGET").unwrap_or("16.0");
                cmd.args(["--minos", min]);
            }
        }
        if let Some(stdlib) = alien_stdlib_dir(alien) {
            cmd.arg("--lib-dir").arg(stdlib);
        }
        for dir in &prep.lib_dirs {
            cmd.arg("--lib-dir").arg(dir);
        }
        for fl in &prep.alien_flags {
            cmd.arg(fl);
        }
        cmd.arg("--out-obj")
            .arg(out_obj)
            .arg("--file")
            .arg(&prep.entry_aln);
        run(cmd, "compile app.aln")
            .map_err(|e| rewrite_alien_diagnostic(&e, &prep.app_aln_text, &prep.stage_dir))
    }

    fn native_cc_and_ar(&self) -> Result<(Command, Command), String> {
        if self.target.contains("-apple-") {
            let apple = apple_target(self.target)?;
            let min = env_value(self.env, apple.min_env).unwrap_or(apple.default_min);
            let triple = apple_triple(self.target, apple.clang_system, min, apple.simulator);
            let mut cc = Command::new("xcrun");
            cc.args(["--sdk", apple.sdk, "clang", "-target", &triple, "-std=c11"]);
            let mut ar = Command::new("xcrun");
            ar.arg("ar");
            return Ok((cc, ar));
        }
        let lower = self.target.replace('-', "_");
        let mut cc = Command::new(find_unix_cc(self.target, self.env));
        cc.args([
            "-std=c11",
            "-fPIC",
            "-ffunction-sections",
            "-fdata-sections",
        ]);
        let ar = Command::new(env_value(self.env, &format!("AR_{lower}")).unwrap_or("ar"));
        Ok((cc, ar))
    }

    fn compile_alien_c_unit(
        &self,
        src: &Path,
        out_obj: &Path,
        release: bool,
        prep: &PreparedAlien,
    ) -> Result<(), String> {
        let (mut cc, _) = self.native_cc_and_ar()?;
        cc.arg("-c")
            .arg(if release { "-O2" } else { "-O0" })
            .args(["-Wno-unused-function", "-Wno-unused-parameter"])
            .arg("-I")
            .arg(self.root.join("app-library/abi/include"))
            .arg("-I")
            .arg(self.root.join("app-library/alien"));
        for inc in &prep.c_includes {
            cc.arg("-I").arg(inc);
        }
        cc.arg(src).arg("-o").arg(out_obj);
        run(cc, "compile app.aln bridge")
    }

    fn archive_alien_staticlib(
        &self,
        objects: &[PathBuf],
        extra_archives: &[PathBuf],
        out_lib: &Path,
    ) -> Result<(), String> {
        let _ = fs::remove_file(out_lib);
        let (_, mut ar) = self.native_cc_and_ar()?;
        ar.arg("rcs").arg(out_lib);
        for obj in objects {
            ar.arg(obj);
        }
        if !extra_archives.is_empty() {
            // Unpack extra static archives into a temp dir so all symbols merge cleanly.
            let unpack = out_lib
                .parent()
                .unwrap_or_else(|| Path::new("."))
                .join("extra_objs");
            let _ = fs::remove_dir_all(&unpack);
            fs::create_dir_all(&unpack).map_err(|e| format!("{}: {e}", unpack.display()))?;
            for (idx, arc) in extra_archives.iter().enumerate() {
                let sub = unpack.join(format!("a{idx}"));
                fs::create_dir_all(&sub).map_err(|e| format!("{}: {e}", sub.display()))?;
                let (_, mut xar) = self.native_cc_and_ar()?;
                xar.current_dir(&sub).arg("x").arg(arc);
                run(xar, "unpack extra archive")?;
                if let Ok(entries) = fs::read_dir(&sub) {
                    for e in entries.flatten() {
                        let p = e.path();
                        if p.extension().and_then(|s| s.to_str()) == Some("o") {
                            ar.arg(p);
                        }
                    }
                }
            }
        }
        run(ar, "archive app.aln")
    }

    fn link_alien_cdylib(
        &self,
        objects: &[PathBuf],
        archives: &[PathBuf],
        link_flags: &[String],
        out_lib: &Path,
        release: bool,
    ) -> Result<(), String> {
        let (mut cc, _) = self.native_cc_and_ar()?;
        cc.args(["-shared", if release { "-O2" } else { "-O0" }]);
        for obj in objects {
            cc.arg(obj);
        }
        for arc in archives {
            cc.arg(arc);
        }
        if self.target.contains("apple") {
            cc.args([
                "-Wl,-dead_strip",
                "-Wl,-exported_symbol,_exact_library_alien",
            ]);
        } else {
            let map = out_lib
                .parent()
                .unwrap_or_else(|| Path::new("."))
                .join("alien_exports.map");
            write_changed(&map, "{\n  global: exact_library_alien;\n  local: *;\n};\n")?;
            cc.args([
                "-Wl,--gc-sections",
                &format!("-Wl,--version-script={}", map.display()),
                "-Wl,--exclude-libs,ALL",
                "-lm",
                "-ldl",
                "-lpthread",
            ]);
        }
        cc.args(link_flags).arg("-o").arg(out_lib);
        run(cc, "link app.aln")
    }
}
