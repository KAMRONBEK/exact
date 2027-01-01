import { describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { APP_CODE_LIBRARY, HTTP_LIBRARY, PROBED_LIBRARY, PROVIDER_LIBRARY, SERVICE_LIBRARY, SURFACE_LIBRARY, SYSTEM_LIBRARY, UNPACKED_LIBRARY, scanCargoManifestText, scanRepoReloadPolicy, scanSourceText } from '../policy.mjs';

const REPO = resolve(import.meta.dir, '../../..');

describe('LLP 1229 static policy & zero-release-bytes containment', () => {
  test('real repository passes 1229/no-in-process-native-patching with zero violations', () => {
    const report = scanRepoReloadPolicy(REPO);
    expect(report.manifestsScanned).toBeGreaterThan(20);
    expect(report.sourcesScanned).toBeGreaterThan(100);
    expect(report.violations).toEqual([]);
    expect(report.ok).toBe(true);
  });

  test('W1 seeded direct libloading dependency in Cargo.toml is refused', () => {
    const seeded = '[package]\nname = "fake-host"\n\n[dependencies]\nlibloading = "0.8"\n';
    const violations = scanCargoManifestText('host/fake/Cargo.toml', seeded);
    expect(violations.length).toBe(1);
    expect(violations[0].kind).toBe('forbidden-dep');
  });

  test('EOF [dev-dependencies] and target dev-dependencies are stripped cleanly without false positives', () => {
    const eofDev = '[package]\nname = "fake-host"\n\n[dev-dependencies]\nlibloading = "0.8"\n';
    expect(scanCargoManifestText('host/fake/Cargo.toml', eofDev)).toEqual([]);
    const eofTargetDev =
      '[package]\nname = "fake-host"\n\n[target.\'cfg(unix)\'.dev-dependencies]\ndlopen2 = "0.7"\n';
    expect(scanCargoManifestText('host/fake/Cargo.toml', eofTargetDev)).toEqual([]);
    // Non-dev section after [dev-dependencies] is still scanned.
    const followedByDeps =
      '[package]\nname = "fake-host"\n\n[dev-dependencies]\nlibloading = "0.8"\n\n[dependencies]\ndlopen = "0.1"\n';
    const violations = scanCargoManifestText('host/fake/Cargo.toml', followedByDeps);
    expect(violations.length).toBe(1);
    expect(violations[0].kind).toBe('forbidden-dep');
  });

  test('W1 seeded crate-type = ["dylib"] is refused', () => {
    const seeded = '[package]\nname = "fake-data"\n\n[lib]\ncrate-type = ["dylib"]\n';
    const violations = scanCargoManifestText('data/fake/Cargo.toml', seeded);
    expect(violations.length).toBe(1);
    expect(violations[0].kind).toBe('forbidden-dylib-crate');
  });

  test('W1 seeded non-allowlisted dlopen patching hook in Rust or JS is refused', () => {
    const rustSeed = 'pub fn hot_swap(p: *const i8) { unsafe { libc::dlopen(p, 1); } }\n';
    const jsSeed = 'import { dlopen } from "bun:ffi";\nconst lib = dlopen("./user_crate.dylib", {});\n';
    expect(scanSourceText('host/fake/src/reload.rs', rustSeed).length).toBe(1);
    expect(scanSourceText('game/dev/bad.mjs', jsSeed).length).toBe(1);
  });

  test("W1 seeded changes to the loader of an app's own provider are refused", () => {
    const loader = readFileSync(join(REPO, PROVIDER_LIBRARY), 'utf8');
    const kinds = (text, file = PROVIDER_LIBRARY) => [...new Set(scanSourceText(file, text).map(v => v.kind))];
    const changed = (from, to) => {
      expect(loader.split(from).length).toBe(2);
      return loader.replace(from, to);
    };
    expect(kinds(loader)).toEqual([]);
    expect(kinds(loader, 'host/linux/src/providers/stream.rs')).toEqual(['forbidden-dlopen']);

    const load = 'let library = dlopen(file.as_ptr(), RTLD_NOW | RTLD_LOCAL);';
    const windows = 'let library = LoadLibraryExW(';
    for (const again of [
      changed(load, `${load}\n        dlopen(newer.as_ptr(), RTLD_NOW);`),
      changed(windows, `LoadLibraryW(newer.as_ptr());\n        ${windows}`),
      changed('if self.module.is_none() {', 'if self.module.is_none() || self.changed() {'),
      changed('if let Some(decode) = self.decode.get() {', 'if let Some(decode) = self.decode.get().filter(|_| !self.changed()) {'),
      changed('Ok(unsafe { entry() })', 'load(newer)'),
    ]) {
      expect(kinds(again)).toEqual(['second-library-load']);
    }
    for (const other of [
      changed('&& (*interface).build == build;', '&& build != 0;'),
      changed('let interface = checked(interface, build)?;', 'let interface = &*interface;'),
    ]) {
      expect(kinds(other)).toEqual(['library-build']);
    }
    for (const close of ['dlclose(library);', 'FreeLibrary(library);']) {
      expect(kinds(changed(load, `${load}\n        ${close}`))).toEqual(['library-unload']);
    }
    for (const elsewhere of [
      changed('std::env::current_exe()', 'std::env::current_dir()'),
      changed('.with_file_name(file)', '.join(file)'),
      changed('let file = file.as_ref();', 'let file = Path::new(&std::env::var("EXACT_MODULES").unwrap());'),
      changed('let (path, build) = &self.library;', 'let (path, build) = &newest();'),
      changed('Some((path.clone(), build))', 'Some((newest(), build))'),
    ]) {
      expect(kinds(elsewhere)).toEqual(['library-path']);
    }
  });

  test('W1 seeded changes to the libraries of a single-file program are refused', () => {
    const source = readFileSync(join(REPO, UNPACKED_LIBRARY), 'utf8');
    const kinds = text => scanSourceText(UNPACKED_LIBRARY, text).map(v => v.kind);
    const changed = (from, to) => {
      expect(source.split(from).length).toBe(2);
      return source.replace(from, to);
    };
    expect(kinds(source)).toEqual([]);
    for (const unchecked of [
      changed('if Sha256::digest(bytes)[..] != digest {', 'if bytes.is_empty() {'),
      changed('verify_library(&path, digest).map_err(', 'std::fs::File::open(&path).map_err('),
      changed('let (path, held) = embedded_library(name, digest, bytes)?;', 'let (path, held) = newest(name)?;'),
      changed('std::mem::forget(held);', 'drop(held);'),
    ]) {
      expect(kinds(unchecked)).toEqual(['library-path']);
    }
  });

  test("W1 seeded changes to the loader of the system's web view are refused", () => {
    const loader = readFileSync(join(REPO, SYSTEM_LIBRARY), 'utf8');
    const kinds = (text, file = SYSTEM_LIBRARY) => [...new Set(scanSourceText(file, text).map(v => v.kind))];
    const changed = (from, to) => {
      expect(loader.split(from).length).toBe(2);
      return loader.replace(from, to);
    };
    expect(kinds(loader)).toEqual([]);
    expect(kinds(loader, 'host/linux/src/desktop/reader.rs')).toEqual(['forbidden-dlopen']);
    const load = 'let library = libloading::Library::new(name)?;';
    expect(kinds(changed(load, `${load} let newer = libloading::Library::new(path)?;`))).toEqual(['second-library-load']);
    expect(kinds(changed(load, `${load} unsafe { dlopen(path, 1) };`))).toEqual(['second-library-load']);
    expect(kinds(changed('std::mem::forget(library);', 'drop(library);'))).toEqual(['library-unload']);
    expect(kinds(changed("name: &'static str", 'name: &Path'))).toEqual(['library-path']);
    const manifest = '[dependencies]\nlibloading = "0.8"\n';
    expect(scanCargoManifestText('host/linux/Cargo.toml', manifest)).toEqual([]);
    expect(scanCargoManifestText('host/macos/Cargo.toml', manifest).length).toBe(1);
  });

  test("W1 seeded changes to the loader of an app's surfaces are refused", () => {
    const loader = readFileSync(join(REPO, SURFACE_LIBRARY), 'utf8');
    const kinds = (text, file = SURFACE_LIBRARY) => [...new Set(scanSourceText(file, text).map(v => v.kind))];
    const changed = (from, to) => {
      expect(loader.split(from).length).toBe(2);
      return loader.replace(from, to);
    };
    expect(kinds(loader)).toEqual([]);
    expect(kinds(loader, 'host/linux/src/desktop/surface.rs')).toEqual(['forbidden-dlopen']);
    const load = 'let library = found(dlopen(path.as_ptr(), RTLD_NOW))?;';
    expect(kinds(changed(load, `${load} let newer = libloading::Library::new(path)?;`))).toEqual(['second-library-load']);
    expect(kinds(changed(load, `${load} dlopen(newer, 1);`))).toEqual(['second-library-load']);
    expect(kinds(changed(load, `${load} dlclose(library);`))).toEqual(['library-unload']);
    expect(kinds(changed(load, 'let library = found(dlopen(newest(), RTLD_NOW))?;'))).toEqual(['library-path']);
    expect(kinds(changed('Library::open(file)', 'Library::open(&newest())'))).toEqual(['library-path']);

    const windows = 'LoadLibraryExW(path.as_ptr(), ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32)';
    expect(kinds(changed('file.as_os_str().encode_wide()', 'newest().encode_wide()'))).toEqual(['library-path']);
    expect(kinds(changed(windows, `${windows}; ${windows}`))).toEqual(['second-library-load']);
    expect(kinds(changed(windows, 'LoadLibraryExW(newest(), ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32)'))).toEqual(['library-path']);
    expect(kinds(changed('GetProcAddress(library,', 'FreeLibrary(library); GetProcAddress(library,'))).toEqual(['library-unload']);

    // The one caller compares the file with the digest in the app's package first.
    const caller = readFileSync(join(REPO, 'host/linux/src/desktop/surface/thread.rs'), 'utf8');
    expect(caller.split('Session::open(').length).toBe(2);
    expect(caller).toContain('sha().and_then(|()| Session::open(file, ');
  });

  test("W1 seeded changes to the loader of an app's compiled code are refused", () => {
    const loader = readFileSync(join(REPO, APP_CODE_LIBRARY), 'utf8');
    const kinds = (text, file = APP_CODE_LIBRARY) => [...new Set(scanSourceText(file, text).map(v => v.kind))];
    const changed = (from, to) => {
      expect(loader.split(from).length).toBe(2);
      return loader.replace(from, to);
    };
    expect(kinds(loader)).toEqual([]);
    expect(kinds(loader, 'host/linux/src/app_code/newest.rs')).toEqual(['forbidden-dlopen']);
    const load = 'let handle = found(dlopen(c_path.as_ptr(), RTLD_NOW), "dlopen")?;';
    expect(kinds(changed(load, `${load} dlopen(newer, 1);`))).toEqual(['second-library-load']);
    expect(kinds(changed(load, `${load} libloading::Library::new(newer);`))).toEqual(['second-library-load']);
    expect(kinds(changed(load, `${load} dlclose(handle);`))).toEqual(['library-unload']);
    expect(kinds(changed(load, 'let handle = found(dlopen(newest(), RTLD_NOW), "dlopen")?;'))).toEqual(['library-path']);
    const open = 'let app = load_entry(path)?;';
    expect(kinds(changed(open, `${open} let newer = load_entry(&newest())?;`))).toEqual(['second-library-load']);
    expect(kinds(changed(open, 'let app = load_entry(&newest())?;'))).toEqual(['library-path']);
    expect(kinds(changed('expected.map(|sha| verify_file(path, sha)).transpose()?', 'Some(File::open(path)?)'))).toEqual(['library-path']);
    expect(kinds(changed('if hash.finalize()[..] != expected {', 'if hash.finalize().is_empty() {'))).toEqual(['library-path']);
    const [windows] = loader.match(/LoadLibraryExW\(\s*wide[^)]*\)[^)]*\)[^)]*\)/);
    expect(kinds(changed(windows, `${windows}; ${windows}`))).toEqual(['second-library-load']);
    expect(kinds(changed(windows, windows.replace('wide.as_ptr()', 'newest()')))).toEqual(['library-path']);
    expect(kinds(changed(windows, windows.replace('LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR', 'LOAD_WITH_ALTERED_SEARCH_PATH')))).toEqual(['library-path']);
    expect(kinds(changed('std::path::absolute(path)', 'std::path::absolute(newest())'))).toEqual(['library-path']);

    // The window hands over the digest in the app's package.
    const caller = readFileSync(join(REPO, 'host/linux/src/desktop/activity.rs'), 'utf8');
    expect(caller.split('AppCode::open_file(').length).toBe(2);
    expect(caller).toMatch(/AppCode::open_file\(\s*&path,\s*Some\(digest\),/);
  });

  test("W1 seeded changes to the loader of the system's HTTP library are refused", () => {
    const loader = readFileSync(join(REPO, HTTP_LIBRARY), 'utf8');
    const kinds = text => [...new Set(scanSourceText(HTTP_LIBRARY, text).map(v => v.kind))];
    const changed = (from, to) => {
      expect(loader.split(from).length).toBe(2);
      return loader.replace(from, to);
    };
    expect(kinds(loader)).toEqual([]);
    const load = 'let handle = unsafe { dlopen(name.as_ptr(), RTLD_NOW) };';
    expect(kinds(changed(load, `${load} unsafe { dlopen(newer, 1) };`))).toEqual(['second-library-load']);
    expect(kinds(changed(load, `${load} unsafe { dlclose(handle) };`))).toEqual(['library-unload']);
    const soup = 'open_so(c"libsoup-3.0.so.0")?';
    expect(kinds(changed(soup, 'open_so(&newest())?'))).toEqual(['library-path']);
    expect(kinds(changed(soup, 'open_so(c"libnewer.so")?'))).toEqual(['library-path']);
  });

  test("W1 seeded changes to the loaders of the system's service libraries are refused", () => {
    const kinds = (path, from, to) => {
      const loader = readFileSync(join(REPO, path), 'utf8');
      expect(loader.split(from).length).toBe(2);
      return scanSourceText(path, loader.replace(from, to)).map(v => v.kind);
    };
    const load = 'let handle = unsafe { dlopen(name.as_ptr(), RTLD_NOW) };';
    expect(kinds(SERVICE_LIBRARY, load, load)).toEqual([]);
    expect(kinds(SERVICE_LIBRARY, load, `${load} unsafe { dlopen(newer, 1) };`)).toEqual(['second-library-load']);
    expect(kinds(SERVICE_LIBRARY, load, `${load} unsafe { dlclose(handle) };`)).toEqual(['library-unload']);
    expect(kinds(SERVICE_LIBRARY, "open_so(name: &'static CStr)", 'open_so(name: &CStr)')).toEqual(['library-path']);

    const probe = 'let h = unsafe { dlopen(name.as_ptr(), 1) };';
    expect(kinds(PROBED_LIBRARY, probe, probe)).toEqual([]);
    expect(kinds(PROBED_LIBRARY, probe, `${probe} unsafe { dlopen(newer, 1) };`)).toEqual(['second-library-load', 'library-use']);
    expect(kinds(PROBED_LIBRARY, 'dlclose(h);', 'dlsym(h, start)();')).toEqual(['library-use']);
    expect(kinds(PROBED_LIBRARY, "name: &'static std::ffi::CStr", 'name: &std::ffi::CStr')).toEqual(['library-path']);
  });

  test('W1 seeded DevCallExported verifies every dev-reload Wasm export is listed in CHECK_ONLY.exports and gated in exports.rs', () => {
    const buildSrc = readFileSync(join(REPO, 'game/web/build.mjs'), 'utf8');
    const exportsSrc = readFileSync(join(REPO, 'game/web/src/exports.rs'), 'utf8');
    const checkOnlyLine = buildSrc.match(/^export const CHECK_ONLY = .+$/m)?.[0] ?? '';
    const devExports = [
      'adopt_staged',
      'probe_fork',
      'forked_save',
      'commit_staged',
      'save_with_content',
      'reconcile_actions',
      'holding_actions',
    ];
    for (const name of devExports) {
      expect(checkOnlyLine).toContain(`'${name}'`);
      expect(exportsSrc).toContain(`${name}(`);
    }
    expect(exportsSrc).toContain('#[cfg(all(target_arch = "wasm32", debug_assertions))]');
    // Seeded DevCallExported: a delivery export list containing any CHECK_ONLY dev export must be flagged.
    const listed = new Set([...checkOnlyLine.matchAll(/'([^']+)'/g)].map(m => m[1]));
    const checkDelivery = exportsList => exportsList.filter(name => listed.has(name));
    expect(checkDelivery(['adopt_staged'])).toEqual(['adopt_staged']);
    expect(checkDelivery(['make', 'advance', 'frame'])).toEqual([]);
  });
});
