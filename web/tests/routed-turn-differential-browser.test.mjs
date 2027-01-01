import { expect, test } from 'bun:test';
import { compare } from './routed-turn-differential/compare.mjs';
import { audit, shortest, signature } from './support/differential.mjs';
import './reply-differential-browser.test.mjs';

test('a refused turn and a stale projection both survive shortest-prefix reduction', () => {
  const before = { url:'/', state:{cart:'0'}, sections:[], exceptions:0 };
  const after = { ...before, url:'/item/a', state:{cart:'1'} };
  const trace = { fixture:'shop', mode:'development', seed:'first', steps:[{op:'open'},{op:'open'}],
    frames:[before, {...before, exceptions:1}, {...before, exceptions:2}] };
  const rows = shortest(compare(trace, [before, {...after, accepted:true}, {...after, accepted:true}]));
  expect(rows.map(({cause, step}) => [cause, step])).toEqual([
    ['accepted state',1], ['caught turn exception',1], ['refused accepted turn',1], ['url',1],
  ]);
  const known = rows.map(signature);
  expect(audit(known, known, 'routed-turn')).toEqual([]);
  expect(audit([], known, 'routed-turn')).toHaveLength(4);
  expect(audit(known, [], 'routed-turn')).toHaveLength(4);
});

test('diagnosis reclassifies parameter-driven visit binding mismatches without throwing on own state', async () => {
  const { diagnosis } = await import('./routed-turn-differential/run.mjs');
  const routerWith = param => ({ tab: 'home', next: 2, tabs: [['home', [[0, 'home', '/', 'home', [], ''], [1, 'detail', '/detail/a', 'home', [param], '']]]] });
  const answer = { url: '/detail/a', state: { cart: 0, own: 1 }, router: routerWith('a') };
  const makeRow = cause => ({ fixture: 'f', mode: 'release', seed: 's', step: 0, prefix: [], cause, expected: 'a: 1', actual: 'b: 1' });

  const sameOwn = { frames: [{ url: '/detail/a', state: { cart: 0, own: 1 }, router: routerWith('b') }] };
  const classified = diagnosis(sameOwn, [answer])[0](makeRow('visit bindings'));
  expect(classified.cause).toBe('cold stack binds wrong visit parameters');
  expect(classified.observation).toBe('visit bindings');

  const rebuiltClassified = diagnosis(sameOwn, [answer])[0](makeRow('cold rebuild / visit bindings'));
  expect(rebuiltClassified.cause).toBe('cold stack binds wrong visit parameters');
  expect(rebuiltClassified.observation).toBe('cold rebuild / visit bindings');

  const diffOwn = { frames: [{ url: '/detail/a', state: { cart: 0, own: 0 }, router: routerWith('b') }] };
  const preserved = diagnosis(diffOwn, [answer])[0](makeRow('visit bindings'));
  expect(preserved.cause).toBe('visit bindings');
  expect(preserved.observation).toBeUndefined();
});

test('generated routed turns agree with the runner except the awaited prefixes', async () => {
  const { run } = await import('./routed-turn-differential/run.mjs');
  const { seedJobs, verifySeeds } = await import('./routed-turn-differential/seeds.mjs');
  const { defaultSeeds, fixtures, tabCounts, rowCounts, lifetimes } = await import('./routed-turn-differential/generate.mjs');
  const requested = Number(process.env.EXACT_ROUTED_TURN_SEEDS ?? defaultSeeds.length);
  expect(Number.isSafeInteger(requested) && requested >= 0).toBe(true);
  const seeds = Math.max(defaultSeeds.length,requested);
  const report = process.env.EXACT_ROUTED_TURN_REPORT ?? 'target/routed-turn-differential.md';
  const generated = await fixtures();
  const acceptedFloor = tabCounts.length * rowCounts.length * lifetimes.length + 1;
  expect(generated).toHaveLength(acceptedFloor);
  const result = await run({generated,seeds,report,seededJobs:seedJobs(generated),verifySeeds});
  expect(result.problems, `${report} lists every disagreement or stale prefix`).toEqual([]);
  expect(result.summary.publications).toBe(acceptedFloor * 2);
}, 600000);

test('a refused route call keeps the other writes that CoreEngine accepts', async () => {
  const {runner} = await import('./routed-turn-differential/run.mjs');
  const {site} = await import('./routed-turn-differential/browser.mjs');
  const {withBrowserApp} = await import('./support/browser.mjs');
  const root = 'replace cannot change the root route. Use push.';
  const missing = {reason:'UnknownRoute', detail:'/absent', fix:'open a URL the app declares'};
  const path = {...missing, detail:'//wrong'};
  const cases = [
    ['missing', '/absent', missing],
    ['root', '/items/1', root],
    ['type', '/items/x', {reason:'Type', detail:'id', fix:'use an exact binary64 unsigned integer (0..=9007199254740991)'}],
    ['query', '/items/1?extra=true', {reason:'UnknownParameter', detail:'extra', fix:'use a parameter declared on this destination'}],
    ['syntax', '/items/1?flag', {reason:'Syntax', detail:'flag', fix:'write each query parameter as name=value'}],
  ];
  const source = `routes nav:
  home "/":
    draft "/draft":
      contact "/contact"
    item "/items/:id: uint"

component App:
  state started = 0
  state finished = 0
  action save(visit: number, url: string):
    started = started + 1
    nav = replaceCovered(nav, visit, url)
    finished = finished + 1
  action change:
    started = started + 1
    nav = replace(nav, "/draft")
    finished = finished + 1
  action changeTo(url: string):
    started = started + 1
    nav = replace(nav, url)
    finished = finished + 1
  action changeItem:
    started = started + 1
    nav = replace(nav, "/items/x")
    finished = finished + 1
  action show(url: string):
    started = started + 1
    nav = push(nav, url)
    finished = finished + 1
  view:
    main:
      text \`\${started}/\${finished}\` testId="writes"
      button "Change" press=change testId="change"
      button "Change item" press=changeItem testId="change-item"
      button "Show" press=show("/items/x") testId="show"
      button "Bad path" press=show("//wrong") testId="bad-path"
      button "Bad path and query" press=show("//wrong?flag") testId="bad-both"
      button "Change dot" press=changeTo("/items/..") testId="change-dot"
      button "Change encoded dot" press=changeTo("/items/%2e%2e") testId="change-encoded"
      button "Change dot query" press=changeTo("/items/..?extra=true") testId="change-dot-query"
      button "Change bad path" press=changeTo("//wrong") testId="change-bad-path"
      button "Change bad escape" press=changeTo("/items/%ZZ") testId="change-bad-escape"
      button "Change no slash" press=changeTo("items/x") testId="change-no-slash"
      button "No slash" press=show("items/x") testId="no-slash"
      button "Bad query" press=show("/items/1?path") testId="bad-query"
      button "Same root" press=changeTo("/?extra=true") testId="change-same"
${cases.map(([id, url]) => `      button "Change ${id}" press=changeTo("${url}") testId="change-${id}"`).join('\n')}
${cases.map(([id, url]) => `      button "${id}" press=save(${id === 'root' ? 0 : 1}, "${url}") testId="${id}"`).join('\n')}
`;
  const fixtures = [
    {id:'plain', source, entries:['/','/draft','/contact']},
    {id:'fallback', source:source.replace('component App:', '  notfound render=build\ncomponent App:'), entries:['/','/draft','/contact']},
  ];
  const refusals = fixture => cases.filter(([id]) => id !== 'missing' || fixture === 'plain');
  const journeys = fixtures.flatMap(({id:fixture}) => [
    {fixture, entry:'/contact', steps:refusals(fixture)
      .map(([id,,report]) => ({op:'press',id,report}))},
    {fixture, entry:'/draft', steps:[{op:'press',id:'change-type'}]},
    {fixture, entry:'/', steps:[
      {op:'press',id:'change',report:root}, {op:'press',id:'change-item',report:root},
      ...refusals(fixture).map(([id,,report]) => ({op:'press',id:'change-'+id,report:id === 'missing' ? report : root})),
      {op:'press',id:'bad-path',report:fixture === 'plain' ? path : null},
      {op:'press',id:'bad-both',report:fixture === 'plain' ? path : null},
      {op:'press',id:'change-dot',accepted:true}, {op:'press',id:'change-encoded',accepted:true},
      {op:'press',id:'change-dot-query'},
      {op:'press',id:'change-bad-path',report:fixture === 'plain' ? path : root},
      {op:'press',id:'change-bad-escape',report:root}, {op:'press',id:'change-no-slash',report:root}, {op:'press',id:'no-slash'},
      {op:'press',id:'bad-query'}, {op:'press',id:'change-same'}, {op:'press',id:'show'},
    ]},
  ]);
  await withBrowserApp('refused-navigation', async (dir, browser) => {
    await runner(dir, fixtures);
    const answers = await runner(dir, fixtures, journeys);
    const host = site(dir);
    const actual = [], expected = [];
    try {
      for (const mode of ['release','development']) for (const [i, journey] of journeys.entries()) {
        const served = host.open({...journey, mode});
        const page = await browser.newPage();
        try {
          await page.goto(served.url);
          // A release page can start its session on the first pointer down.
          await page.getByTestId(journey.steps[0].id).dispatchEvent('pointerdown');
          await page.waitForFunction(() => !!navigation.currentEntry.getState()?.router);
          let before = await page.evaluate(() => {
            window.reports = [];
            console.error = error => reports.push(error);
            return navigation.currentEntry.getState();
          });
          let commits = 0;
          for (const [n, {id,report,accepted = !!report}] of journey.steps.entries()) {
            const engine = answers[i][n + 1];
            expect(engine.router).toEqual(answers[i][0].router);
            expect(engine.accepted, id).toBe(accepted);
            if (accepted) commits++;
            expect(engine.nodes.writes.text).toBe(`${commits}/${commits}`);
            await page.getByTestId(id).click();
            const result = await page.evaluate(() => ({
              url:location.pathname + location.search + location.hash,
              writes:document.querySelector('[data-testid=writes]').textContent,
              reports:reports.splice(0),
              state:navigation.currentEntry.getState(),
            }));
            const key = [mode,journey.fixture,journey.entry,id];
            const reports = report ? [report] : !accepted && mode === 'development' ? ['exact: refused turn, changes undone.'] : [];
            actual.push([...key, result.url, result.writes, result.reports, result.state.router]);
            expected.push([...key, engine.url, engine.nodes.writes.text, reports, before.router]);
            // Even a replacement that rolls the turn back must leave focus and scroll alone.
            if (report || (!accepted && id.startsWith('change-'))) {
              actual.push([...key, result.state]);
              expected.push([...key, before]);
            }
            before = result.state;
          }
        } finally {
          await page.close();
          served.close();
        }
      }
      expect(host.failures).toEqual([]);
      expect(actual).toEqual(expected);
    } finally {
      host.close();
    }
  });
}, 180000);
