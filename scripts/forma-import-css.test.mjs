// `forma import css` (LLP 1153 D6.2): a stylesheet's custom properties written into app.forma between markers.
// The subset it translates, each thing it refuses by name (leaving app.forma unchanged and creating no file when
// absent), each scheme's value by CSS's cascade, an author's tokens kept outside the markers, a second import
// rewriting only its block, and one that would leave the author's tokens refused writing nothing. Runs the debug
// compiler the lane builds, as forma-dtcg.test.mjs does.
import { expect, test } from 'bun:test';
import { spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { resolve } from 'node:path';

const ROOT = resolve(import.meta.dir, '..');
const compiler = resolve(process.env.CARGO_TARGET_DIR ?? resolve(ROOT, 'target'), 'debug', process.platform === 'win32' ? 'contract.exe' : 'contract');

/** An app directory holding `files`, the import of its tokens.css run in it, and what it printed and wrote. */
function imported(files, again = []) {
  const dir = mkdtempSync(resolve(tmpdir(), 'forma-import-css-'));
  try {
    const run = (written) => {
      for (const [name, text] of Object.entries(written)) writeFileSync(resolve(dir, name), text);
      const r = spawnSync(compiler, ['forma', 'import', 'css', 'tokens.css', '--app', '.'], { cwd: dir, encoding: 'utf8' });
      const formaPath = resolve(dir, 'app.forma');
      return {
        status: r.status,
        stdout: r.stdout,
        stderr: r.stderr,
        out: `${r.stdout}${r.stderr}`,
        design: existsSync(formaPath) ? readFileSync(formaPath, 'utf8') : null,
      };
    };
    return [run(files), ...again.map(run)];
  } finally { rmSync(dir, { recursive: true, force: true }); }
}

const SUBSET = `/* the brand */
:root {
  --ink: #1d1d1f;
  --paper: #ffffff;
  --space-row: 12px;
  --radius: 0.5rem;
  --heading: var(--ink);
  --accent: var(--ink, #0000ee) !important;
}
@media (prefers-color-scheme: dark) {
  :root { --ink: #f5f5f7; --paper: #000000; --space-row: 12px; }
}
`;

test('the subset: :root tokens, a dark redeclaration as light-dark(), a var() as a reference', () => {
  const [r] = imported({ 'tokens.css': SUBSET });
  expect(r.status).toBe(0);
  expect(r.design).toBe(`forma app

theme
  // forma:import tokens.css
  ink = light-dark(#1d1d1f, #f5f5f7)
  paper = light-dark(#ffffff, #000000)
  space-row = 12px
  radius = 0.5rem
  heading = ink
  accent = ink
  // forma:end
`);
  // Each token written, with the kind the evaluator gave it; the fallback dropped is said.
  expect(r.out).toContain('6 tokens between `// forma:import tokens.css` and `// forma:end`');
  expect(r.out).toContain('  ink = light-dark(#1d1d1f, #f5f5f7)  color');
  expect(r.out).toContain('  space-row = 12px  length');
  expect(r.out).toMatch(/ {2}accent = ink {2}color {2}\(its fallback dropped/);
  expect(r.out).not.toContain('refused');
});

test('the report gives each token its kind and names the role it overrides', () => {
  const [r] = imported({ 'tokens.css': `:root {
  --ink: #111111;
  --background: #ffffff;
  --label: #333333;
  --field: #f2f2f2;
  --CaNvAs: #fafafa;
  --secondary-label: var(--ink, #000000);
}
@media (prefers-color-scheme: dark) {
  :root { --ink: #eeeeee; --background: #000000; }
}
` });
  expect(r.status).toBe(0);
  expect(r.out.split('\n').filter((line) => line.startsWith('  '))).toEqual([
    '  ink = light-dark(#111111, #eeeeee)  color',
    '  background = light-dark(#ffffff, #000000)  color  (overrides role background)',
    '  label = #333333  scheme=fixed  color  (overrides role label)',
    '  field = #f2f2f2  scheme=fixed  color  (overrides role Field)',
    '  CaNvAs = #fafafa  scheme=fixed  color  (overrides role Canvas)',
    '  secondary-label = ink  color  (overrides role secondary-label)  (its fallback dropped: a token is never undefined)',
  ]);
});

test('each thing outside the subset is refused by name, and nothing is written', () => {
  const [r] = imported({ 'tokens.css': `:root {
  --ink: #111111;
  --h: 220;
  --brand: hsl(var(--h) 50% 40%);
  --grid: 1fr 2fr;
  --1x: 4px;
  --orphan: var(--missing);
  --link: var(--ink);
  --edge: var(--ink, #000) var(--paper);
  ---ink: #000000;
}
.dark { --ink: #eeeeee; }
[data-theme="dark"] { --ink: #dddddd; }
@media (prefers-color-scheme: dark) { :root { --only-dark: #000000; } }
@media (min-width: 600px) { :root { --ink: #222222; } }
` });
  expect(r.status).toBe(1);
  expect(r.stdout).toBe('');
  expect(r.stderr).toContain('nothing written');
  const refused = r.out.split('\n').filter((l) => l.startsWith('  refused ')).map((l) => l.slice('  refused '.length));
  const why = (name) => refused.filter((l) => l.startsWith(`${name}: `)).join('\n');
  expect(why('--ink')).toContain('`.dark` is a scope the page switches');
  expect(why('--ink')).toContain('`[data-theme="dark"]` is a scope the page switches');
  expect(why('--ink')).toContain('`@media (min-width: 600px) { :root }` is neither block the import reads');
  expect(why('--brand')).toContain('composed around a `var()`');
  // A `var()` with a fallback is a reference only when that call is the whole value.
  expect(why('--edge')).toContain('composed around a `var()`');
  expect(why('--grid')).toContain('`grid = 1fr 2fr`');
  expect(why('--1x')).toContain('names no Forma token');
  // Exactly the `--` goes: `---ink` is `-ink`, which no Forma name is.
  expect(why('---ink')).toContain('names no Forma token');
  expect(why('--orphan')).toContain('`orphan = missing`');
  // The evaluator types it and the compiler refuses it: `link` is drawn in the app's tint.
  expect(why('--link')).toContain('`link = ink`: [lower-');
  expect(why('--only-dark')).toContain('declared only under `prefers-color-scheme: dark`');
  // Any refusal writes nothing and creates no design file.
  expect(r.design).toBeNull();
  expect(r.out).not.toContain('scheme=fixed');
  expect(r.out).not.toContain('no dark value in the stylesheet');
});

// A colour with no dark value is one colour in both schemes in CSS, so it is written `scheme=fixed` and the build does
// not ask for a dark side; a reference, a length and a system colour (which follows the scheme) carry no mark.
test('a colour the stylesheet gives one value is marked scheme=fixed', () => {
  const [r] = imported({ 'tokens.css': ':root { --bg: #f5f6f8; --text: var(--bg); --gap: 4px; --field: Canvas; --line: light-dark(#dddddd, #333333); }\n' });
  expect(r.status).toBe(0);
  expect(r.design).toContain('  bg = #f5f6f8  scheme=fixed\n  text = bg\n  gap = 4px\n  field = Canvas\n  line = light-dark(#dddddd, #333333)\n');
  expect(r.out).toContain('  bg = #f5f6f8  scheme=fixed  color');
  expect(r.out).toContain('  field = Canvas  color  (overrides role Field)');
  expect(r.out).toContain('1 colour has no dark value in the stylesheet, so it is marked `scheme=fixed`');
});

test("each scheme's value is the declaration CSS's cascade gives it", () => {
  const [r] = imported({ 'tokens.css': `:root { --ink: #111111; --line: #cccccc !important; --muted: #777777; }
@media (prefers-color-scheme: dark) { :root { --ink: #eeeeee; --line: #333333; --muted: #999999 !important; } }
:root { --ink: #333333; --line: #dddddd; --muted: #888888; }
html { --rule: #101010; }
:root { --rule: #202020; }
html { --rule: #303030; }
:root { --nested: #101010; @media (prefers-color-scheme: dark) { --nested: #efefef; } }
` });
  expect(r.status).toBe(0);
  // A later :root wins the dark scheme too; an !important one wins either scheme it applies in;
  // :root outranks html whatever their order; the dark query nested in :root, CSS Nesting's form,
  // is the dark side as the query around :root is.
  expect(r.design).toContain(`  // forma:import tokens.css
  ink = #333333  scheme=fixed
  line = #cccccc  scheme=fixed
  muted = light-dark(#888888, #999999)
  rule = #202020  scheme=fixed
  nested = light-dark(#101010, #efefef)
  // forma:end
`);
});

test("the author's tokens stay outside the markers, and a second import rewrites only its block", () => {
  const design = `forma shop

axes
  density = regular | compact

theme
  brand = #c8102e  scheme=fixed
  ink = #000000
  card = light-dark(paper, #1c1c1e)
`;
  const [first, second, third, fourth] = imported(
    { 'app.forma': design, 'tokens.css': ':root { --ink: #111111; --paper: #ffffff; --line: #dddddd; }\n' },
    [
      { 'tokens.css': ':root { --paper: #ffffff; --line: #dddddd; }\n' },
      { 'tokens.css': ':root { --paper: #fafafa; --rule: var(--line2); --line2: #cccccc; }\n' },
      { 'tokens.css': ':root { --rule: var(--line2); --line2: #cccccc; }\n' },
    ],
  );
  // The author's `ink` stays theirs; refusing `--ink` leaves app.forma unchanged.
  expect(first.status).toBe(1);
  expect(first.stdout).toBe('');
  expect(first.out).toContain('refused --ink: the design declares `ink` outside the import\'s markers');
  expect(first.out).toContain('nothing written');
  expect(first.design).toBe(design);
  // Without `--ink`, the import succeeds and `card` reads the imported `paper`.
  expect(second.status).toBe(0);
  expect(second.design).toBe(`${design}  // forma:import tokens.css
  paper = #ffffff  scheme=fixed
  line = #dddddd  scheme=fixed
  // forma:end
`);
  // A later import rewrites only its marker block.
  expect(third.status).toBe(0);
  expect(third.design).toBe(`${design}  // forma:import tokens.css
  paper = #fafafa  scheme=fixed
  rule = line2
  line2 = #cccccc  scheme=fixed
  // forma:end
`);
  // Without `--paper`, the author's `card` would name no token: the file is left as it was.
  expect(fourth.status).toBe(1);
  expect(fourth.stdout).toBe('');
  expect(fourth.out).toContain("is refused outside the import's markers, so it is left as it was");
  expect(fourth.out).toMatch(/app\.forma:\d+:\d+: .*`paper`/);
  expect(fourth.design).toBe(third.design);
});

const SCOPE_HINT =
  '`forma import css` reads only `:root` (or `html`) declarations outside other selectors, layers, and at-rules (with optional `@media (prefers-color-scheme: dark)`); for scoped themes, see `forma import shadcn` and `forma import tailwind` (`contract vocab css`, docs/contract-for-agents.md#importing-a-shadcn-or-tailwind-theme).';

function hintLines(out) {
  return out.split('\n').filter((line) => line === SCOPE_HINT);
}

test('a scope refusal prints one fixed scoped-theme sentence once after the refusals and writes nothing', () => {
  // Unlayered :root + .dark (the issue's reproduction): exits 1, creates no file when absent,
  // emits no scheme=fixed / "no dark value" note, and ends with the fixed hint printed once.
  const shadcnCss = `:root { --background: white; --foreground: #111; --primary: #222; --radius: 8px; }
.dark { --background: black; --foreground: #eee; --primary: #ddd; }
`;
  const [shadcnInline] = imported({ 'tokens.css': shadcnCss });
  expect(shadcnInline.status).toBe(1);
  expect(shadcnInline.stdout).toBe('');
  expect(shadcnInline.stderr).toContain('nothing written');
  expect(shadcnInline.out).not.toContain('scheme=fixed');
  expect(shadcnInline.out).not.toContain('no dark value in the stylesheet');
  expect(shadcnInline.design).toBeNull();
  expect(hintLines(shadcnInline.out)).toHaveLength(1);
  expect(shadcnInline.out.trimEnd().endsWith(SCOPE_HINT)).toBe(true);

  // With an existing app.forma, a :root + .dark refusal leaves it byte-for-byte unchanged.
  const priorDesign = 'forma shop\n\ntheme\n  brand = #c8102e  scheme=fixed\n';
  const [shadcnExisting] = imported({ 'app.forma': priorDesign, 'tokens.css': shadcnCss });
  expect(shadcnExisting.status).toBe(1);
  expect(shadcnExisting.stdout).toBe('');
  expect(shadcnExisting.design).toBe(priorDesign);
  expect(hintLines(shadcnExisting.out)).toHaveLength(1);
  expect(shadcnExisting.out.trimEnd().endsWith(SCOPE_HINT)).toBe(true);

  // Every scoped CSS fixture in forma/tests/import/ writes nothing and triggers the fixed hint once.
  for (const fixture of [
    'shadcn-neutral.css',
    'shadcn-blue.css',
    'shadcn-neutral-themes.css',
    'tailwind-project.css',
    'tailwind-theme.css',
  ]) {
    const css = readFileSync(resolve(ROOT, 'forma/tests/import', fixture), 'utf8');
    const [r] = imported({ 'tokens.css': css });
    expect(r.status).toBe(1);
    expect(r.stdout).toBe('');
    expect(r.design).toBeNull();
    expect(hintLines(r.out)).toHaveLength(1);
    expect(r.out.trimEnd().endsWith(SCOPE_HINT)).toBe(true);
  }

  // Selector, layer, and at-rule refusals each write nothing and print the fixed hint once.
  for (const css of [
    ':root { --ink: white }\n[data-theme="dark"] { --ink: black }\n',
    '@layer base { :root { --ink: white } }\n',
    '@theme { --color-rose: red }\n',
    ':root { --ink: white }\n@variant dark { --ink: black }\n',
    ':root { --ink: white }\n@media (min-width: 600px) { :root { --ink: black } }\n',
    ':root { --radius: 8px }\nbutton.compact { --radius: 2px }\n',
  ]) {
    const [r] = imported({ 'tokens.css': css });
    expect(r.status).toBe(1);
    expect(r.stdout).toBe('');
    expect(r.design).toBeNull();
    expect(hintLines(r.out)).toHaveLength(1);
    expect(r.out.trimEnd().endsWith(SCOPE_HINT)).toBe(true);
  }

  // Outside-marker refusal alongside a scoped refusal leaves app.forma untouched and prints the hint once.
  const existing = `forma shop

theme
  card = light-dark(paper, #1c1c1e)
  // forma:import tokens.css
  paper = #ffffff  scheme=fixed
  // forma:end
`;
  const [leftAlone] = imported({
    'app.forma': existing,
    'tokens.css': ':root { --ink: #111; }\n.dark { --ink: #eee; }\n',
  });
  expect(leftAlone.status).toBe(1);
  expect(leftAlone.stdout).toBe('');
  expect(leftAlone.design).toBe(existing);
  expect(leftAlone.out).toContain("is refused outside the import's markers, so it is left as it was");
  expect(hintLines(leftAlone.out)).toHaveLength(1);
  expect(leftAlone.out.trimEnd().endsWith(SCOPE_HINT)).toBe(true);
});

test('non-scope refusals and empty ignored blocks do not print the scoped-theme hint', () => {
  const [clean] = imported({ 'tokens.css': SUBSET });
  expect(clean.status).toBe(0);
  expect(hintLines(clean.out)).toHaveLength(0);

  const [emptyDark] = imported({ 'tokens.css': ':root { --ink: #111111; }\n.dark { color: red; }\n' });
  expect(emptyDark.status).toBe(0);
  expect(hintLines(emptyDark.out)).toHaveLength(0);

  const existing = 'forma app\n\ntheme\n  taken = #000000  scheme=fixed\n';
  const [nonScope] = imported({
    'app.forma': existing,
    'tokens.css': `:root {
  --taken: #111111;
  --1x: 4px;
  --h: 220;
  --brand: hsl(var(--h) 50% 40%);
  --orphan: var(--missing);
}
@media (prefers-color-scheme: dark) { :root { --only-dark: #000000; } }
`,
  });
  expect(nonScope.status).toBe(1);
  expect(nonScope.stdout).toBe('');
  expect(nonScope.design).toBe(existing);
  expect(nonScope.out).toContain('refused --taken:');
  expect(nonScope.out).toContain('refused --only-dark:');
  expect(hintLines(nonScope.out)).toHaveLength(0);
});

test('contract vocab css and var name the scoped-theme import verbs, supported selectors, and renamed tokens', () => {
  for (const topic of ['css', 'var']) {
    const r = spawnSync(compiler, ['vocab', topic], { cwd: ROOT, encoding: 'utf8' });
    expect(r.status).toBe(0);
    expect(r.stdout).toContain('forma import css');
    expect(r.stdout).toContain('forma import shadcn');
    expect(r.stdout).toContain('forma import tailwind');
    expect(r.stdout).toContain('.dark');
    expect(r.stdout).toContain('.theme-blue');
    expect(r.stdout).toContain('[data-theme=blue]');
    expect(r.stdout).toContain('var(--shadcn.ink)');
    expect(r.stdout).toContain('var(--tw.ink)');
  }

  // `css` never recommends bare `[data-theme]` (which `forma import shadcn` reports unmapped).
  const cssVocab = spawnSync(compiler, ['vocab', 'css'], { cwd: ROOT, encoding: 'utf8' });
  expect(cssVocab.stdout).not.toContain('[data-theme]');
  // In `var`, bare `[data-theme]` appears only in `forma import css`'s refusal sentence, not for `forma import shadcn`.
  const varVocab = spawnSync(compiler, ['vocab', 'var'], { cwd: ROOT, encoding: 'utf8' });
  const afterCssRefusal = varVocab.stdout.slice(varVocab.stdout.indexOf('is refused by name'));
  expect(afterCssRefusal).not.toContain('[data-theme]');

  // Every selector and `var(--...)` token name those topics document imports cleanly and compiles.
  const dir = mkdtempSync(resolve(tmpdir(), 'forma-vocab-examples-'));
  try {
    const shadcnCss = resolve(dir, 'shadcn.css');
    writeFileSync(
      shadcnCss,
      ':root { --ink: white; --accent: #111 }\n.dark { --ink: black }\n[data-theme=blue] { --ink: #00f }\n.theme-blue { --accent: #00f }\n',
    );
    const sh = spawnSync(compiler, ['forma', 'import', 'shadcn', shadcnCss], { cwd: dir, encoding: 'utf8' });
    expect(sh.status).toBe(0);
    const shJson = JSON.parse(sh.stdout);
    expect(shJson.unmapped).toEqual([]);
    expect(shJson.ops.some((op) => op.op === 'add-token' && op.name === 'shadcn.ink' && op.value === 'light-dark(white, black)')).toBe(true);

    const twCss = resolve(dir, 'tailwind.css');
    writeFileSync(twCss, '@theme { --color-ink: white }\n.dark { --color-ink: black }\n');
    const tw = spawnSync(compiler, ['forma', 'import', 'tailwind', twCss], { cwd: dir, encoding: 'utf8' });
    expect(tw.status).toBe(0);
    const twJson = JSON.parse(tw.stdout);
    expect(twJson.unmapped).toEqual([]);
    expect(twJson.ops.some((op) => op.op === 'add-token' && op.name === 'tw.ink' && op.value === 'light-dark(white, black)')).toBe(true);

    writeFileSync(
      resolve(dir, 'app.forma'),
      'forma app\n\ntheme\n  shadcn.ink = light-dark(white, black)\n  tw.ink = light-dark(white, black)\n',
    );
    writeFileSync(
      resolve(dir, 'app.contract'),
      'component App\n  view\n    column\n      text "a" color="var(--shadcn.ink)"\n      text "b" color="var(--tw.ink)"\n',
    );
    const built = spawnSync(compiler, ['build', 'app.contract', '-o', 'app.plan'], { cwd: dir, encoding: 'utf8' });
    expect(built.status).toBe(0);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});
