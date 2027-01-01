// Static policy scanner for LLP 1229 D1/D2 (`1229/no-in-process-native-patching`):
// Refuses direct `libloading`/`dlopen`/`dlopen2` Cargo dependencies, `crate-type = ["dylib"]`
// app/game reload crates, and non-allowlisted `dlopen` / native hot-patching hooks in non-test
// sources under `host/`, `data/`, `cli/`, and `game/`.
// Five files may load a library: three take one that the build made for the installed app, with its
// provider, its surfaces or its compiled code, and two take a library of the system. One more file
// unpacks the libraries that a single-file program holds.
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { join, relative, resolve } from 'node:path';

/**
 * Exact verified allowlist for OS-libc `bun:ffi` `dlopen` calls (e.g. `flock`, `renamex_np`,
 * `renameat2`). Each entry is still verified to load ONLY OS libc names, never user libraries.
 */
export const OS_LIBC_DLOPEN_ALLOWLIST = new Set();

/** Loads an app's own provider, which is no reload while the file holds `PROVIDER_LIBRARY_RULES`. */
export const PROVIDER_LIBRARY = 'host/linux/src/providers/library.rs';
const LOADERS = /\b(?:dlopen|dlmopen|LoadLibrary\w*)\s*\(/g;
const PROVIDER_LIBRARY_RULES = [
  ['second-library-load', 'loads a library in more than one place, or not only once for a provider and once for its decoder', code => {
    const calls = system => (system.match(LOADERS) ?? []).length - (system.match(/\bfn (?:dlopen|LoadLibraryExW)\s*\(/g) ?? []).length;
    const systems = code.split('#[cfg(windows)]');
    return systems.length === 2 && systems.every(system => calls(system) === 1) &&
      !FORBIDDEN_CRATES.test(code) && (code.match(/= entry\(/g) ?? []).length === 1 &&
      // The declaration and two calls.
      (code.match(/\bload\(/g) ?? []).length === 3 &&
      /if self\.module\.is_none\(\) \{\s*let interface = load\(&self\.path\)/.test(code) &&
      /if let Some\(decode\) = self\.decode\.get\(\) \{\s*return Ok\(\*decode\);\s*\}[^{}]*\{ checked\(load\(path\)\?, \*build\) \}/.test(code);
  }],
  ['library-unload', 'unloads a library, so another build could take its place', code => !/\b(?:dlclose|FreeLibrary\w*)\b/.test(code)],
  ['library-path', 'takes a library that is neither in the folder of the program nor the file its caller has checked', code =>
    (code.match(/\bLibrary::new\(/g) ?? []).length === 1 &&
      /let file = file\.as_ref\(\);\s*let path = if file\.is_absolute\(\) \{\s*file\.to_owned\(\)\s*\} else \{\s*std::env::current_exe\(\)[^;{}]*\.with_file_name\(file\)\s*\};\s*let library = Some\(\(path\.clone\(\), build\)\);\s*let open = move \|\| Box::new\(Library::new\(path, build, window\)\)/.test(code) &&
      /let \(path, build\) = &self\.library;/.test(code)],
  // The file can change between the two loads, so each compares the build.
  ['library-build', 'takes a library of another build', code =>
    /&& \(\*interface\)\.build == build;\s*same\.then\(/.test(code) &&
      /unsafe fn open\([^)]*\)[^{]*\{\s*unsafe \{\s*let interface = checked\(interface, build\)\?;/.test(code)],
];

/** Opens the system's WebKitGTK for an `iframe`, while the file holds `SYSTEM_LIBRARY_RULES`. */
export const SYSTEM_LIBRARY = 'host/linux/src/desktop/reader/webkit.rs';
const SYSTEM_LIBRARY_MANIFEST = 'host/linux/Cargo.toml';
const SYSTEM_LIBRARY_RULES = [
  ['second-library-load', 'loads a library in more than one place', code =>
    (code.match(FORBIDDEN_CRATES_ANYWHERE) ?? []).length === 2 && /\blibloading::Library::new\(name\)/.test(code) &&
      /\blibloading::Error\b/.test(code) && !code.match(LOADERS)],
  ['library-unload', 'can unload the library, so another build could take its place', code => /\bstd::mem::forget\(library\);/.test(code)],
  ['library-path', 'takes a name that the program does not hold as a constant', code =>
    (code.match(/\bfn open\(/g) ?? []).length === 1 && /\bfn open\(name: &'static str\)/.test(code)],
];

/** Loads the surfaces of an app, which is no reload while the file holds `SURFACE_LIBRARY_RULES`. */
export const SURFACE_LIBRARY = 'host/linux/src/desktop/surface/library.rs';
const SURFACE_LIBRARY_RULES = [
  ['second-library-load', 'loads a library in more than one place', code =>
    // One declaration and one call per platform.
    (code.match(LOADERS) ?? []).length === 4 && /\bfn dlopen\(/.test(code) &&
      /\bfn LoadLibraryExW\(/.test(code) && !code.match(FORBIDDEN_CRATES_ANYWHERE)],
  PROVIDER_LIBRARY_RULES[1],
  ['library-path', 'takes another file than the one that its caller has checked', code =>
    (code.match(/\bLibrary::open\(/g) ?? []).length === 1 &&
      /#\[cfg\(windows\)\]\s*fn open\(file: &Path\)/.test(code) &&
      code.includes('let path: Vec<_> = file.as_os_str().encode_wide().chain([0]).collect();') &&
      code.includes('LoadLibraryExW(path.as_ptr(), ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32)') &&
      /#\[cfg\(not\(windows\)\)\]\s*fn open\(file: &Path\)[^{]*\{\s*let path = CString::new\(file\.[^;]*;[\s\S]*\bdlopen\(path\.as_ptr\(\)/.test(code) &&
      /pub fn open\(file: &Path, [^)]*\)[^{]*\{\s*let library = Library::open\(file\)/.test(code)],
];

/** Loads an app's compiled code (LLP 1279), which is no reload while the file holds `APP_CODE_LIBRARY_RULES`. */
export const APP_CODE_LIBRARY = 'host/linux/src/app_code.rs';
const APP_CODE_LIBRARY_RULES = [
  ['second-library-load', 'loads a library in more than one place', code =>
    // One declaration and one call per platform, in the one function that opens a file.
    (code.match(LOADERS) ?? []).length === 4 && /\bfn dlopen\(/.test(code) &&
      /\bfn LoadLibraryExW\(/.test(code) && !code.match(FORBIDDEN_CRATES_ANYWHERE) &&
      (code.match(/\bload_entry\(/g) ?? []).length === 2],
  PROVIDER_LIBRARY_RULES[1],
  ['library-path', 'takes another file than the one that it has checked against the digest', code =>
    /let mut file = options\s*\.open\(path\)[\s\S]*?if hash\.finalize\(\)\[\.\.\] != expected \{\s*return Err\(/.test(code) &&
      /pub fn open_file\(\s*path: &Path,\s*expected: Option<\[u8; 32\]>,[^{]*\{\s*let file = expected\.map\(\|sha\| verify_file\(path, sha\)\)\.transpose\(\)\?;\s*let app = load_entry\(path\)\?;/.test(code) &&
      /let absolute = std::path::absolute\(path\)[^;]*;\s*let wide: Vec<u16> = absolute\.as_os_str\(\)\.encode_wide\(\)\.chain\(\[0\]\)\.collect\(\);/.test(code) &&
      // The search for its dependencies leaves out the working directory and PATH.
      /LoadLibraryExW\(\s*wide\.as_ptr\(\),\s*ptr::null_mut\(\),\s*LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR \| LOAD_LIBRARY_SEARCH_SYSTEM32,\s*\)/.test(code) &&
      /let c_path =\s*CString::new\(path\.as_os_str\(\)[^;]*;[\s\S]*\bdlopen\(c_path\.as_ptr\(\), RTLD_NOW\)/.test(code)],
];

/** Opens the system's libsoup for the requests of an app's compiled code, while the file holds `HTTP_LIBRARY_RULES`. */
export const HTTP_LIBRARY = 'host/linux/src/library_http/soup_ffi.rs';
const HTTP_LIBRARY_RULES = [
  ['second-library-load', 'loads a library in more than one place', code =>
    (code.match(LOADERS) ?? []).length === 2 && /\bfn dlopen\(/.test(code) &&
      /\bfn open_so\(name: &(?:'static )?CStr\)[^{]*\{\s*let handle = unsafe \{ dlopen\(name\.as_ptr\(\), RTLD_NOW\) \};/.test(code) &&
      !code.match(FORBIDDEN_CRATES_ANYWHERE)],
  PROVIDER_LIBRARY_RULES[1],
  ['library-path', 'takes a name that the program does not hold as a constant', code =>
    (code.match(/\bopen_so\(/g) ?? []).length === 1 + (code.match(/\bopen_so\(c"lib(?:glib|gobject|gio)-2\.0\.so\.0"\)|\bopen_so\(c"libsoup-3\.0\.so\.0"\)/g) ?? []).length],
];

/** Opens the system's libraries for the services of an app's compiled code, while the file holds `SERVICE_LIBRARY_RULES`. */
export const SERVICE_LIBRARY = 'host/linux/src/app_code_services/linux_dbus.rs';
const SERVICE_LIBRARY_RULES = [
  HTTP_LIBRARY_RULES[0],
  PROVIDER_LIBRARY_RULES[1],
  ['library-path', 'takes a name that the program does not hold as a constant', code =>
    /\bfn open_so\(name: &'static CStr\)/.test(code)],
];

/** Asks whether the build machine has a library and runs none of its code, while the file holds `PROBED_LIBRARY_RULES`. */
export const PROBED_LIBRARY = 'cli/src/ops/release/service_probes.rs';
const PROBED_LIBRARY_RULES = [
  ['second-library-load', 'loads a library in more than one place', code =>
    (code.match(LOADERS) ?? []).length === 2 && /\bfn dlopen\(/.test(code) && !code.match(FORBIDDEN_CRATES_ANYWHERE)],
  ['library-use', 'does more with a library than close it', code =>
    /let h = unsafe \{ dlopen\(name\.as_ptr\(\), 1\) \};\s*if h\.is_null\(\) \{\s*false\s*\} else \{\s*unsafe \{\s*dlclose\(h\);\s*\}\s*true\s*\}/.test(code) &&
      !/\bdlsym\b/.test(code)],
  ['library-path', 'takes a name that the program does not hold as a constant', code =>
    /\bfn has_shared_lib\(name: &'static std::ffi::CStr\)/.test(code)],
];

/** Unpacks the libraries that a single-file program holds, while it keeps `UNPACKED_LIBRARY_RULES`. */
export const UNPACKED_LIBRARY = 'host/windows/app/src/modules.rs';
const UNPACKED_LIBRARY_RULES = [
  ['library-path', 'hands over a library whose bytes the program does not hold or has not checked', code =>
    /fn unpack\([\s\S]*?\) -> [^{]*\{\s*use [^;]*;\s*use [^;]*;\s*if Sha256::digest\(bytes\)\[\.\.\] != digest \{\s*return Err\(/.test(code) &&
      /verify_library\(&path, digest\)\.map_err\([^;]*\)\s*\};\s*let held = cached\(\)/.test(code) &&
      /pub fn library\(name: &str, digest: \[u8; 32\], bytes: &\[u8\]\) -> Result<PathBuf, String> \{\s*let \(path, held\) = embedded_library\(name, digest, bytes\)\?;\s*std::mem::forget\(held\);\s*Ok\(path\)\s*\}/.test(code)],
];
const LOADED_LIBRARIES = new Map([
  [PROVIDER_LIBRARY, PROVIDER_LIBRARY_RULES],
  [SYSTEM_LIBRARY, SYSTEM_LIBRARY_RULES],
  [SURFACE_LIBRARY, SURFACE_LIBRARY_RULES],
  [APP_CODE_LIBRARY, APP_CODE_LIBRARY_RULES],
  [HTTP_LIBRARY, HTTP_LIBRARY_RULES],
  [SERVICE_LIBRARY, SERVICE_LIBRARY_RULES],
  [PROBED_LIBRARY, PROBED_LIBRARY_RULES],
  [UNPACKED_LIBRARY, UNPACKED_LIBRARY_RULES],
]);

const ALLOWED_OS_LIBC_NAMES = /(?:libSystem\.B\.dylib|libc\.so\.6|kernel32\.dll|process\.platform)/;
const SCAN_DIRS = ['host', 'data', 'cli', 'game'];
const SKIP_DIRS = new Set(['target', 'node_modules', '.git', 'dist', 'dist-kept', 'tests', 'benches', 'examples', 'trials', 'fixtures']);
const FORBIDDEN_CARGO_DEPS = /^\s*(libloading|dlopen|dlopen2)\s*=/m;
const FORBIDDEN_DYLIB_CRATE_TYPE = /^\s*crate-type\s*=\s*\[[^\]]*["']dylib["'][^\]]*\]/m;
const FORBIDDEN_CRATES = /\b(?:libloading::|dlopen2::)/;
const FORBIDDEN_CRATES_ANYWHERE = /\b(?:libloading|dlopen2)\b/g;
const FORBIDDEN_SOURCE_CALLS = /\b(?:libloading::|dlopen2::|libc::dlopen\b|dlopen\s*\()/;

function walk(root, dir, out = []) {
  if (!existsSync(dir)) return out;
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const full = join(dir, entry.name);
    if (entry.isSymbolicLink()) continue;
    if (entry.isDirectory()) {
      if (SKIP_DIRS.has(entry.name)) continue;
      walk(root, full, out);
    } else if (entry.isFile()) {
      out.push(full);
    }
  }
  return out;
}

/** Scans a single Cargo.toml manifest text for forbidden dynamic-reload dependencies or crate types. */
export function scanCargoManifestText(relPath, text) {
  const violations = [];
  // Strip [dev-dependencies] sections since test harnesses are excluded.
  const withoutDev = text.replace(
    /^\[(?:dev-dependencies|target\.[^\]]+\.dev-dependencies)\][\s\S]*?(?=^\[|$(?![\s\S]))/gm,
    '',
  );
  const depMatch = withoutDev.match(FORBIDDEN_CARGO_DEPS);
  const system = relPath === SYSTEM_LIBRARY_MANIFEST && depMatch?.[1] === 'libloading';
  if (depMatch && !system) {
    violations.push({
      file: relPath,
      kind: 'forbidden-dep',
      detail: `direct native dynamic-loader dependency \`${depMatch[1]}\` is refused by LLP 1229 D1/D2`,
    });
  }
  if (FORBIDDEN_DYLIB_CRATE_TYPE.test(withoutDev)) {
    violations.push({
      file: relPath,
      kind: 'forbidden-dylib-crate',
      detail: 'crate-type = ["dylib"] is refused for app/game hosts by LLP 1229 D1/D2',
    });
  }
  return violations;
}

/** Scans a single non-test source file for forbidden `dlopen` / `libloading` patching hooks. */
export function scanSourceText(relPath, text) {
  const rules = LOADED_LIBRARIES.get(relPath);
  if (rules) {
    const code = text.replace(/^\s*\/\/.*$/gm, '');
    return rules.filter(([, , holds]) => !holds(code)).map(([kind, problem]) => ({
      file: relPath,
      kind,
      detail: `${relPath} ${problem}, which LLP 1229 D2 refuses`,
    }));
  }
  if (!FORBIDDEN_SOURCE_CALLS.test(text)) return [];
  if (OS_LIBC_DLOPEN_ALLOWLIST.has(relPath)) {
    // Allowlisted OS-libc callers must only reference OS libc symbols, never user libraries.
    const lines = text.split('\n');
    const bad = [];
    lines.forEach((line, idx) => {
      if (/\bdlopen\s*\(/.test(line) && !ALLOWED_OS_LIBC_NAMES.test(line) && !/dlopen\s*\(\s*lib\b/.test(line)) {
        bad.push({
          file: relPath,
          line: idx + 1,
          kind: 'non-libc-dlopen',
          detail: `allowlisted file ${relPath} called dlopen with a non-OS-libc target`,
        });
      }
    });
    return bad;
  }
  const lines = text.split('\n');
  const violations = [];
  lines.forEach((line, idx) => {
    const trimmed = line.trim();
    if (trimmed.startsWith('//') || trimmed.startsWith('*')) return;
    if (FORBIDDEN_SOURCE_CALLS.test(line)) {
      violations.push({
        file: relPath,
        line: idx + 1,
        kind: 'forbidden-dlopen',
        detail: `in-process native dynamic loading (\`${trimmed.slice(0, 80)}\`) is refused by LLP 1229 D1/D2`,
      });
    }
  });
  return violations;
}

/** Scans `repoRoot` against `1229/no-in-process-native-patching`. */
export function scanRepoReloadPolicy(repoRoot) {
  const root = resolve(repoRoot);
  const violations = [];
  let manifestsScanned = 0;
  let sourcesScanned = 0;

  const rootCargo = join(root, 'Cargo.toml');
  if (existsSync(rootCargo)) {
    manifestsScanned += 1;
    violations.push(...scanCargoManifestText('Cargo.toml', readFileSync(rootCargo, 'utf8')));
  }

  for (const sub of SCAN_DIRS) {
    for (const full of walk(root, join(root, sub))) {
      const rel = relative(root, full).split('\\').join('/');
      if (rel.endsWith('/Cargo.toml') || rel === 'Cargo.toml') {
        manifestsScanned += 1;
        violations.push(...scanCargoManifestText(rel, readFileSync(full, 'utf8')));
      } else if (
        (rel.endsWith('.rs') || rel.endsWith('.mjs') || rel.endsWith('.js')) &&
        !rel.includes('/tests/') &&
        !rel.endsWith('_tests.rs') &&
        !rel.endsWith('.test.mjs') &&
        rel !== 'game/dev/policy.mjs'
      ) {
        sourcesScanned += 1;
        violations.push(...scanSourceText(rel, readFileSync(full, 'utf8')));
      }
    }
  }

  return { ok: violations.length === 0, manifestsScanned, sourcesScanned, violations };
}
