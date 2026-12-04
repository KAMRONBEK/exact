import { expect, test } from 'bun:test';
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { categories, census, ceilingFor, check as checkSeams, compare } from './seam-ratchets.mjs';
import { gateParts } from './gate.mjs';
import { seamCensus } from './probes/seamcensus.mjs';
import { discover, rustFunctions } from './probes/rustcensus.mjs';

function fixture(run) {
  const root = mkdtempSync(join(tmpdir(), 'exact-seam-ratchets-'));
  const write = (path, source) => {
    mkdirSync(dirname(join(root, path)), { recursive: true });
    writeFileSync(join(root, path), source);
  };
  for (const [file, owner] of [
    ['ExactKit/IOS/NodeViewIOS.swift', 'NodeView'], ['ExactKit/Mac/NodeViewMac.swift', 'NodeView'],
    ['ExactKit/IOS/PresenterIOS.swift', 'Presenter'], ['ExactKit/Mac/PresenterMac.swift', 'Presenter'],
    ['ExactCore/Bridge.swift', 'Runtime'],
  ]) write(`host/apple/Sources/${file}`, `class ${owner} {}`);
  write('runner/src/runner.rs', 'impl<D> Runner<D> {}');
  write('host/apple/src/lib.rs', '');
  const save = () => write('scripts/seam-ceilings.json', JSON.stringify(ceilingFor(census(root), 'fixture')));
  try { run({ root, write, save, check: checkSeams }); }
  finally { rmSync(root, { recursive: true, force: true }); }
}

const path = 'host/apple/Sources/ExactKit/Casts.swift';
const original = 'func old(_ view: Any) { let node = view as? NodeView }';

test('an added cast fails, names its site, and passes after removing it', () => fixture(({ root, write, save, check }) => {
  write(path, original); save();
  write(path, original + '\nfunc added(_ view: Any) { let node = view as! NodeView }');
  const lines = [];
  expect(check({ root, report: line => lines.push(line) })).toBe(1);
  expect(lines.join('\n')).toContain('nodeViewCasts: 2 / 1; GREW by 1');
  expect(lines.join('\n')).toContain(`new: ${path}:2: view as! NodeView`);
  write(path, original);
  expect(check({ root, report: () => {} })).toBe(0);
}));

test('a cast at file scope cannot escape the count', () => fixture(({ root, write, save, check }) => {
  save();
  write(path, 'let node = view as? NodeView');
  expect(check({ root, report: () => {} })).toBe(1);
  expect(census(root).nodeViewCasts).toHaveLength(1);
}));

test('a fall requires lowering in the same commit, and --lower cannot raise any ceiling', () => fixture(({ root, write, save, check }) => {
  write(path, original); save();
  write(path, '');
  const lines = [];
  expect(check({ root, report: s => lines.push(s) })).toBe(1);
  expect(lines.join('\n')).toContain('fell by 1');
  expect(lines.join('\n')).toContain('bun scripts/seam-ratchets.mjs --lower');
  expect(check({ root, lower: true, report: () => {} })).toBe(0);
  expect(check({ root, report: () => {} })).toBe(0);
  const saved = readFileSync(join(root, 'scripts/seam-ceilings.json'), 'utf8');
  write(path, original);
  expect(check({ root, lower: true, report: () => {} })).toBe(1);
  expect(readFileSync(join(root, 'scripts/seam-ceilings.json'), 'utf8')).toBe(saved);
}));

test('all five counts grow independently; comments, literals, visibility and nested signatures are parsed', () => fixture(({ root, write, save, check }) => {
  save();
  write(path, `
    /* /* nested */ as? NodeView .superview */
    let text = #"as! NodeView .superview"#
    func walk(_ view: Any) {
      let parent = view.superview
      let node = parent as? NodeView
      let children = node?.subviews
    }
    func ignored() { print("as? NodeView") }
  `);
  write('host/apple/Sources/ExactCore/Bridge.swift', `class Runtime {
    func result(
      _ callback: (Int) -> Void
    ) -> (Int, String) { (1, "") }
    private func hidden() -> Int { 0 }
    func later() async -> Int { 0 }
    func void() -> Void {}
    func unit() -> () {}
    func callback(_ done: (Int) -> Void) {}
  }`);
  write('runner/src/runner.rs', `
    // pub fn decoy() -> CommitReceipt {}
    impl<D> Runner<D> {
      pub fn result<F: Fn(u64)>(&self, f: F) -> Result<Option<CommitReceipt>, Error> { todo!() }
      pub fn aggregate(&self) -> Advanced { todo!() }
      pub(crate) fn hidden(&self) -> CommitReceipt { todo!() }
      fn private(&self) -> CommitReceipt { todo!() }
      #[cfg(test)] pub fn test_only() -> CommitReceipt { todo!() }
    }
    impl Other { pub fn result() -> CommitReceipt { todo!() } }
    macro_rules! exported { () => {
      #[unsafe(no_mangle)] pub extern "C" fn shared() {}
    }; }
  `);
  write('host/apple/src/lib.rs', `
    exact_runner::exported!();
    #[no_mangle] pub extern "C" fn new_export() {}
    #[export_name = "renamed"] extern "C" fn internal() {}
    pub extern "C" fn mangled() {}
    const TEXT: &str = r#"#[no_mangle] pub extern "C" fn fake() {}"#;
    #[cfg(test)] mod tests { #[no_mangle] pub extern "C" fn test_only() {} }
  `);
  const sites = census(root);
  expect(Object.fromEntries(categories.map(k => [k, sites[k].length]))).toEqual({
    nodeViewCasts: 1, treeWalks: 2, synchronousBridgeReturns: 1, runnerReceiptMethods: 2, appleAbiExports: 3,
  });
  const lines = [];
  expect(check({ root, report: s => lines.push(s) })).toBe(1);
  expect(lines.filter(s => s.includes('GREW'))).toHaveLength(5);
}));

test('site matching survives shifted lines and names a duplicate cast added on the same line', () => fixture(({ root, write, save, check }) => {
  write(path, original); save();
  write(path, '\n\n' + original);
  expect(check({ root, report: () => {} })).toBe(0);
  write(path, original.replace(' }', '; let other = view as? NodeView }'));
  const lines = [];
  expect(check({ root, report: s => lines.push(s) })).toBe(1);
  expect(lines.filter(s => s.includes('new:'))).toHaveLength(1);
}));

test('invalid ceilings fail closed and a decrease never hides growth in another count', () => {
  const empty = Object.fromEntries(categories.map(k => [k, []]));
  const saved = ceilingFor(empty, 'fixture');
  saved.counts.nodeViewCasts = { ceiling: 1, sites: ['old'] };
  const sites = { ...empty, appleAbiExports: [{ id: 'new', path: 'new.rs', line: 1, text: 'export' }] };
  const result = compare(sites, saved);
  expect(result.grown).toEqual(['appleAbiExports']);
  expect(result.fallen).toEqual(['nodeViewCasts']);
  delete saved.counts.treeWalks;
  expect(compare(empty, saved).grown).toEqual(['treeWalks']);
});

test('bridge closures return values even when their result is Void or unit', () => fixture(({ root, write, save, check }) => {
  save();
  write('host/apple/Sources/ExactCore/Bridge.swift', `final class Runtime {
    func asyncCallback() -> (Int) async -> Void { { _ in } }
    func callback() -> (Int) -> Void { { _ in } }
    func unitCallback() -> () -> () { {} }
    func constrained<T>() -> (T) -> Void where T: Equatable { { _ in } }
    func void() -> Void {}
    func unit() -> () {}
    func constrainedVoid<T>(_ value: T) -> Void where T: Equatable {}
    func later() async -> (Int) -> Void { { _ in } }
  }`);
  expect(census(root).synchronousBridgeReturns.map(s => s.text)).toEqual([
    'func asyncCallback ( ) -> ( Int ) async -> Void',
    'func callback ( ) -> ( Int ) -> Void',
    'func constrained < T > ( ) -> ( T ) -> Void where T : Equatable',
    'func unitCallback ( ) -> ( ) -> ( )',
  ]);
  expect(check({ root, report: () => {} })).toBe(1);
}));

test('static bridge methods count while static stored model properties stay excluded', () => fixture(({ root, write, save, check }) => {
  save();
  write('host/apple/Sources/ExactCore/Bridge.swift', `final class Runtime {
    package static func extra() -> Batch { fatalError() }
    private static func hidden() -> Batch { fatalError() }
    static func void() -> Void {}
  }`);
  write('host/apple/Sources/ExactKit/IOS/NodeViewIOS.swift', `class NodeView {
    static let shared = 1
    let model = 2
  }`);
  expect(census(root).synchronousBridgeReturns.map(s => s.text)).toEqual(['func extra ( ) -> Batch']);
  expect(seamCensus({ root: join(root, 'host/apple'), countsOnly: true }).inventory
    .filter(s => s.owner === 'NodeView').flatMap(s => s.names)).toEqual(['model']);
  expect(check({ root, report: () => {} })).toBe(1);
}));

test('receipt constraints do not turn a unit or unrelated return into a receipt', () => fixture(({ root, write, save, check }) => {
  save();
  write('runner/src/runner.rs', `impl<D> Runner<D> {
    pub fn observe<F>(&self, f: F) where F: FnOnce(CommitReceipt) {}
    pub fn explicit_unit<F>(&self, f: F) -> () where F: FnOnce(Advanced) {}
    pub fn unrelated<F>(&self, f: F) -> bool where F: FnOnce(Dispatched) { true }
  }`);
  save();
  expect(census(root).runnerReceiptMethods).toHaveLength(0);
  expect(check({ root, report: () => {} })).toBe(0);
  write('runner/src/extra.rs', `impl<D> Runner<D> {
    pub fn receipt<F>(&self, f: F) -> Result<CommitReceipt, E> where F: FnOnce() { todo!() }
  }`);
  expect(census(root).runnerReceiptMethods.map(s => s.text)).toEqual(['Runner::receipt']);
  expect(check({ root, report: () => {} })).toBe(1);
}));

test('Swift ABI exports count in Sources and optional arms, excluding comments, strings and tests', () => fixture(({ root, write, save, check }) => {
  save();
  write('host/apple/webarm/WebArm.swift', `
    // @_cdecl("comment") func fake() {}
    let text = "@_cdecl(\\"literal\\") func fake() {}"
    @_cdecl("exact_new_export") public func callback() {}
  `);
  write('host/apple/modules/Module.swift', '@_cdecl("exact_module") public func callback() {}');
  write('host/apple/Sources/Widget.swift', '@_cdecl("exact_widget") public func callback() {}');
  write('host/apple/tests/Fixture.swift', '@_cdecl("test_only") public func callback() {}');
  expect(census(root).appleAbiExports.map(s => s.text).sort()).toEqual([
    'exact_module', 'exact_new_export', 'exact_widget',
  ]);
  const lines = [];
  expect(check({ root, report: s => lines.push(s) })).toBe(1);
  expect(lines.join('\n')).toContain('exact_new_export');
}));

test('probe deltas are informational and survive lowering the enforcement ceilings', () => fixture(({ root, write, save, check }) => {
  write(path, original); save();
  const file = 'scripts/seam-ceilings.json';
  const saved = JSON.parse(readFileSync(join(root, file), 'utf8'));
  const probe = { commit: 'probe-commit', counts: Object.fromEntries(categories.map(k => [k, 0])) };
  write(file, JSON.stringify({ ...saved, probe }));
  const lines = [];
  expect(check({ root, report: s => lines.push(s) })).toBe(0);
  expect(lines.join('\n')).toContain('probe-commit');
  expect(lines.join('\n')).toContain('nodeViewCasts: 1 / 1; vs probe 0: +1');
  write(path, '');
  expect(check({ root, lower: true, report: () => {} })).toBe(0);
  expect(JSON.parse(readFileSync(join(root, file), 'utf8')).probe).toEqual(probe);
}));

test('Swift strings without new seams leave the census and gate unchanged', () => fixture(({ root, write, save, check }) => {
  const file = 'host/apple/soundarm/SoundArm.swift';
  const exported = '@_cdecl("exact_existing") public func callback() {}';
  write(file, exported); save();
  const before = census(root);
  write(file, exported + String.raw`
    let page = """
    <p>say "hello</p>
    @_cdecl("not_an_export")
    """
    let raw = ##"@_cdecl("also_not_an_export")"##
    let unicode = "exact_\u{5f}a"
    let interpolated = "value: \("@_cdecl(\"not_an_export\")")"
  `);
  expect(census(root)).toEqual(before);
  expect(check({ root, report: () => {} })).toBe(0);
}));

test('Swift export names decode raw, multiline and Unicode literals', () => fixture(({ root, write, save, check }) => {
  save();
  write('host/apple/soundarm/SoundArm.swift', String.raw`
    @_cdecl(#"exact_raw"#) public func raw() {}
    @_cdecl("exact_\u{5f}a") public func unicode() {}
    @_cdecl("""
      exact_multi
      """) public func multiline() {}
    @_cdecl(##"exact_\##u{62}"##) public func rawUnicode() {}
    @_cdecl(#"""
      exact_\#
      continued
      """#) public func continued() {}
  `);
  expect(census(root).appleAbiExports.map(s => s.text)).toEqual([
    'exact__a', 'exact_b', 'exact_continued', 'exact_multi', 'exact_raw',
  ]);
  const lines = [];
  expect(check({ root, report: s => lines.push(s) })).toBe(1);
  expect(lines.join('\n')).toContain('appleAbiExports: 5 / 0; GREW by 5');
  expect(lines.join('\n')).toContain('exact_multi');
}));

test('optional-binding blocks keep edges outside the block in their enclosing member', () => fixture(({ root, write, save, check }) => {
  for (const binding of ['if', 'while']) {
    const source = `class Control {
      var row: NodeView? {
        func parent(_ view: UIView?) -> NodeView? {
          var at = view?.superview
          ${binding} let v = at { if let node = v as? NodeView { return node }; at = v.superview }
          return nil
        }
        return parent(self)
      }
      func unrelated(_ view: UIView) { consume(view.superview) }
    }`;
    write(path, source); save();
    expect(census(root).treeWalks).toHaveLength(2);
    write(path, source.replace('view?.superview', 'view?.superview?.superview'));
    expect(census(root).treeWalks).toHaveLength(3);
    const lines = [];
    expect(check({ root, report: s => lines.push(s) })).toBe(1);
    expect(lines.join('\n')).toContain('treeWalks: 3 / 2; GREW by 1');
  }
}));

test('bridge modifiers and attributes apply across lines without leaking between declarations', () => fixture(({ root, write, save, check }) => {
  const file = 'host/apple/Sources/ExactCore/Bridge.swift';
  write(file, `class Runtime {
    private func secret() -> Int { 0 }
    @available(*, deprecated, message: "private")
    package static func visible() -> Int { 0 }
    func other() -> Int { 0 }
  }`);
  save();
  const expected = census(root).synchronousBridgeReturns;
  write(file, `class Runtime {
    private
    @available(*, deprecated, message: "private")
    func secret() -> Int { 0 }
    @available(
      *, deprecated, message: "private"
    )
    package
    static
    func visible() -> Int { 0 }
    func other() -> Int { 0 }
  }`);
  expect(census(root).synchronousBridgeReturns.map(s => s.id)).toEqual(expected.map(s => s.id));
  expect(check({ root, report: () => {} })).toBe(0);
  write(file, `class Runtime {
    private
    func secret() -> Int { 0 }
  }`);
  expect(census(root).synchronousBridgeReturns).toHaveLength(0);
}));

test('parenthesized conditional and forced NodeView casts count with their complete expressions', () => fixture(({ root, write, save, check }) => {
  save();
  write(path, `func parent(_ view: UIView) {
    let node = view.superview as? (NodeView)
    let another = view as! ((NodeView))
    if view is (NodeView) { consume(view) }
    let pair = view as? (NodeView, Other)
  }`);
  expect(census(root).nodeViewCasts.map(s => s.text)).toEqual([
    'view as! ((NodeView))', 'view.superview as? (NodeView)',
  ]);
  expect(census(root).treeWalks).toHaveLength(1);
  expect(check({ root, report: () => {} })).toBe(1);
}));

test('the Rust census reads generic impl headers and counts each export definition once', () => fixture(({ root, write }) => {
  write('runner/src/runner.rs', `
    impl<D: Source<Vec<Item>>> Runner<D> where D: for<'a> Source<&'a Item> {
      pub const fn new_receipt<F: Fn(u64)>(&self, f: F) -> Result<Option<CommitReceipt>, Error> { todo!() }
      pub fn r#raw_completion(&mut self) -> CommitReceipt { todo!() }
      pub fn new_completion(&mut self, outcome: Outcome) {}
    }
    impl Reply { pub fn send(&mut self, outcome: Outcome) -> CommitReceipt { todo!() } }
  `);
  write('runner/src/external.rs', `macro_rules! shared_exports { () => {
    #[no_mangle] pub extern "C" fn new_external() {}
  }; }`);
  for (const file of ['imported', 'again']) write(`host/apple/src/${file}.rs`, 'exact_runner::shared_exports!();');
  write('host/apple/src/extra.rs', `macro_rules! exports { () => {
      #[unsafe(no_mangle)] pub unsafe extern "C" fn new_apple() {}
      #[export_name = "aliased_export"] extern "C" fn internal_name() {}
      #[no_mangle] pub extern fn implicit_c() {}
    }; }
    #[cfg(unix)] #[no_mangle] pub extern "C" fn platform_answer() {}
    #[cfg(windows)] #[no_mangle] pub extern "C" fn platform_answer() {}
    #[no_mangle] pub unsafe extern "system" fn Java_new_answer() {}
  `);
  write('host/painted/src/lib.rs', '#[no_mangle] pub extern "C" fn another_host() {}');
  const { receipts, exports } = discover(root);
  expect(receipts.map(s => s.symbol)).toEqual(['Runner::new_receipt', 'Runner::raw_completion']);
  expect(exports.map(s => `${s.file}: ${s.symbol}`).sort()).toEqual([
    'host/apple/src/extra.rs: aliased_export', 'host/apple/src/extra.rs: implicit_c', 'host/apple/src/extra.rs: new_apple',
    'host/apple/src/extra.rs: platform_answer', 'host/apple/src/extra.rs: platform_answer',
    'runner/src/external.rs: new_external',
  ]);
}));

test('raw runner identifiers retain their normalized API name and receipt', () => {
  const { functions } = rustFunctions('runner/src/fixture.rs', `
    impl<D> r#Runner<D> { pub fn r#new_completion(&mut self) -> CommitReceipt { todo!() } }
  `);
  expect(functions).toHaveLength(1);
  expect(functions[0]).toMatchObject({ owner: 'Runner', name: 'new_completion', public: true });
  expect(functions[0].returnType).toMatch(/CommitReceipt/);
});

test('extern without an ABI string exports the default C ABI', () => {
  const { functions } = rustFunctions('host/apple/src/fixture.rs', `
    #[no_mangle] pub extern fn new_completion() {}
    #[unsafe(export_name = "implicit_alias")] pub unsafe extern fn r#aliased() {}
    #[no_mangle] pub extern "Rust" fn rust_abi() {}
  `);
  expect(functions.map(f => f.cExport)).toEqual([true, true, false]);
  expect(functions[1].exportName).toBe('implicit_alias');
});

test('the lexer excludes strings, nested comments and test items without hiding following APIs', () => {
  const code = `
    // pub fn fake() -> CommitReceipt {}
    /* outer /* pub fn fake() {} */ still a comment */
    const RAW: &str = br##"pub fn fake() {}"##;
    const NORMAL: &str = "http://example/ /* fake */";
    const CHAR: char = '{';
    struct State { #[cfg(test)] calls: usize, value: u64 }
    #[cfg(test)] use crate::{Fake, Other};
    impl<D> Runner<D> {
      #[cfg(test)] pub fn test_only() {}
      pub(crate) fn internal() {}
      pub fn real<'a>(&'a self) -> CommitReceipt { todo!() }
    }
    #[cfg(test)] mod nested { impl<D> Runner<D> { pub fn fake() {} } }
    impl<D> Runner<D> { pub fn after() {} }
  `;
  const f = rustFunctions('runner/src/fixture.rs', code).functions;
  expect(f.filter(f => f.public).map(f => f.name)).toEqual(['real', 'after']);
  expect(rustFunctions('runner/src/fixture_tests.rs', code).functions).toHaveLength(0);
  expect(rustFunctions('runner/src/tests/fixture.rs', code).functions).toHaveLength(0);
  expect(() => rustFunctions('host/apple/src/new.rs', `
    macro_rules! new_export { ($name:ident) => { #[no_mangle] pub extern "C" fn $name() {} }; }
  `)).toThrow(/computed API name/);
  expect(() => rustFunctions('runner/src/broken.rs', 'impl Runner<D> {')).toThrow(/unclosed/);
});

test('the blocking gate runs the census and these tests', () => {
  expect(gateParts.some(p => p[2].includes('scripts/seam-ratchets.mjs'))).toBe(true);
  expect(gateParts.find(p => p[0] === 'scripts')[2]).toContain('./scripts/seam-ratchets.test.mjs');
});
