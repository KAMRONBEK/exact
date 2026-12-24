import {expect, test} from 'bun:test';
import {mkdtempSync, writeFileSync} from 'node:fs';
import {join, resolve} from 'node:path';
import {byTestId} from './dialog-regressions.mjs';

// Each command opens the other page and then scrolls something on it. `show` stays.
const commands = {
  show: 'scrollIntoView("mark", block="start")',
  reveal: 'scrollIntoView("mark", block="start")',
  nudge: 'scrollBy("box", 0, 90)',
  slide: 'scrollBy("box", 90, 0)',
  row: 'scrollIntoView("rows", 30, block="start")',
  enter: 'scrollIntoView("rows", 30, block="start")\n    focus("row-30")',
  field: 'focus("deep")',
  search: 'focus("search")\n    scrollBy("results", 0, 90)',
};
const names = Object.keys(commands);
const each = line => names.map(name => line(name) + '\n').join('');
const source = `routes nav
  home "/" Page
    render=build
  far "/far" Page
    render=build
  notfound Page
    render=build
component App
  state found = false
  provide
    found = found
    find = find
${each(name => `    ${name} = ${name}`)}  action find
    found = true
${each(name => `  action ${name}\n${name === 'show' ? '' : '    nav = push(nav, path("far"))\n'}    ${commands[name]}`)}  view
    column
      outlet
component Page
  inject
    found: bool
    find: action
${each(name => `    ${name}: action`)}  view
    column
${each(name => `      button "${name}" press=${name} testId="${name}"`)}      input id="search" value="" focus=find aria-label="Search"
      if found
        column id="results" testId="results" height=120 overflow-y="auto"
          box height=600 flex-shrink=0
      column id="box" testId="box" height=120 width=200 overflow="auto"
        box height=300 width=600 flex-shrink=0
        text "Mark" id="mark"
        box height=300 flex-shrink=0
      list id="rows" testId="rows" virtualized=true estimated-item-height=40 height="200px"
        for row in range(60) key=row
          button row.toString() press=show id=\`row-\${row}\` height="40px"
      box height=3000 flex-shrink=0
      button "Deep" press=show id="deep"
`;

// A page long enough that its navigation code loads with the first link.
const paragraphs = name => Array.from({length:45}, (_, i) =>
  `        text "${name} paragraph ${i}, long enough for a file."\n`).join('');
const deferredSource = `routes nav
  home "/"
  second "/second"
component App
  derive page = top(nav).name
  action show
    scrollIntoView("mark", block="start")
  action follow(url: string)
    nav = go(nav, url)
  view
    column navigationKey=\`\${top(nav).id}\` navigate=follow
      if page == "home"
        link "Second" href="/second"
        button "Show" press=show testId="show"
        column id="box" testId="box" height=120 overflow-y="auto"
          box height=300 flex-shrink=0
          text "Mark" id="mark"
          box height=300 flex-shrink=0
${paragraphs('Home')}      if page == "second"
        link "Home" href="/"
${paragraphs('Second')}`;

// A page is placed in the frame after it opens. Each case holds that frame until the command
// has run.
const head = `<head><script>{const frame=requestAnimationFrame,held=[];
  globalThis.hold=()=>{globalThis.requestAnimationFrame=run=>held.push(run)};
  globalThis.release=()=>{globalThis.requestAnimationFrame=frame;for(const run of held.splice(0))frame(run);
    return new Promise(done=>frame(()=>frame(done)))};hold()}</script>`;
const held = html => html.replace('<head>', head);

const root = `(document.getElementById('host')?.shadowRoot ?? document)`;
const press = command => `${root}.querySelector('${byTestId(command)}').click()`;
const run = ({evaluate}, command) => evaluate(`(async()=>{
  ${press(command)};
  await release();
  const top = box => Math.round(${root}.querySelector(box)?.scrollTop ?? 0);
  return [top('${byTestId('box')}'), top('${byTestId('rows')}'), top('${byTestId('results')}'), scrollY > 2000, document.activeElement.id.split('@')[0]];
})()`);

const cases = {
  reveal: [300, 0, 0, false, ''],
  nudge: [90, 0, 0, false, ''],
  slide: [0, 0, 0, false, ''],
  row: [0, 1200, 0, false, ''],
  enter: [0, 1200, 0, false, 'row-30'],
  field: [0, 0, 0, true, 'deep'],
  search: [0, 0, 90, false, 'search'],
};

export function registerScrollCommands({modes, page, publisher, temp}) {
  for (const mode of modes)
    test(`${mode} a command that scrolls keeps its place on the page that it opened`, async () => {
      for (const [command, place] of Object.entries(cases))
        await page(mode, source, async p => {
          await p.evaluate('release().then(hold)');
          expect(await run(p, command), command).toEqual(place);
        }, {seed:held});
    });

  test('the frame that places a page undoes a scroll that the turn did not mark', async () => {
    for (const [command, place] of Object.entries(cases))
      await page('release', source, async p => {
        await p.evaluate('release().then(hold)');
        expect(await run(p, command), command).toEqual([0, 0, 0, false, place.at(-1)]);
      }, {seed:html => held(html).replace('kept.set(', '[].push(')});
  });

  test('the frame places what no command moved and what the app binds', async () => {
    const bound = source.replace('id="box"', 'id="box" scrollTop=50');
    for (const [command, place, app = source] of [
      ['row', [0, 0]], ['nudge', [0, 200]], ['slide', [150, 0]], ['nudge', [0, 50], bound],
    ])
      await page('release', app, async p => {
        expect(await p.evaluate(`(async()=>{
          await release();
          hold();
          ${press(command)};
          const box = ${root}.querySelector('${byTestId('box')}');
          box.scrollTo(150, 200);
          await release();
          return [box.scrollLeft, box.scrollTop];
        })()`), command).toEqual(place);
      }, {seed:held});
  });

  test('a scroll does not reach the page that the user returns to', async () => {
    await page('release', source, async p => {
      expect(await p.evaluate(`(async()=>{
        const box = () => ${root}.querySelector('${byTestId('box')}');
        await release();
        box().scrollTop = 200;
        await release();
        hold();
        ${press('reveal')};
        await navigation.back().finished;
        await release();
        return box().scrollTop;
      })()`)).toBe(200);
    }, {seed:held});
  });

  test('a command works before and after the navigation code loads', async () => {
    await page('release', deferredSource, async p => {
      const loaded = `performance.getEntriesByType('resource').length`;
      const follow = name => p.evaluate(`(async()=>{
        const link = document.querySelector('a[href="${name}"]');
        link.click();
        while (link.isConnected) await new Promise(done => setTimeout(done));
        await release();
      })()`);
      const show = `(${press('show')},${root}.querySelector('${byTestId('box')}').scrollTop)`;
      const before = await p.evaluate(loaded);
      expect(await p.evaluate(show)).toBe(300);
      await follow('/second');
      expect(await p.evaluate(loaded), 'the link loads the navigation code').toBeGreaterThan(before);
      await follow('/');
      expect(await p.evaluate(show)).toBe(300);
    }, {seed:held});
  });

  test('an embedded app keeps a reveal that runs before its first frame', async () => {
    const app = mkdtempSync(join(temp(), 'embed-')), output = join(app, 'site');
    writeFileSync(join(app, 'app.json'), JSON.stringify({
      app:{id:'dev.exact.embed', name:'Embed'}, web_routes:{client_shell:true},
    }));
    writeFileSync(join(app, 'app.contract'), source.replaceAll('\n    render=build', ''));
    const args = ['--static-web', 'build', app, '--embed', '--out', output, '--json'];
    const built = Bun.spawnSync([publisher(), ...args]);
    expect(built.exitCode, built.stdout.toString()).toBe(0);
    const html = `<!doctype html>${head}</head><div id=host></div>
      <script type=module>import {mount} from '/index.js';mount(document.getElementById('host'));globalThis.mounted=true</script>`;
    await page('release', {html, output:resolve(output)}, async p => {
      await p.evaluate(`new Promise(done=>{const wait=()=>globalThis.mounted?done():setTimeout(wait);wait()})`);
      expect((await run(p, 'show'))[0]).toBe(300);
    });
  });
}
