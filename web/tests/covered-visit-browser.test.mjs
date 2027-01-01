// LLP 1212 D1: `replaceCovered` changes a page under the current one, whose history entry keeps
// the old address until the person arrives at it.
import {expect} from 'bun:test';
import {readFileSync} from 'node:fs';
import {join} from 'node:path';
import {prose, publishedPages} from './support/published-pages.mjs';

const {published, holdScripts} = publishedPages();
const guide = readFileSync(join(import.meta.dir, '../../docs/site/pages/navigation.md'), 'utf8');
const [, app] = guide.split('### Replace a screen under the current one\n')[1].match(/```contract\n(.*?\n)```/s);
const replace = (source, from, to) => {
  expect(source).toContain(from);
  return source.replace(from, to);
};
// The contact is long enough to scroll, and it can go back by the app's own action.
const source = replace(replace(app, '  action follow(url', '  action leave:\n    nav = back(nav)\n  action follow(url'),
  '      input bind=note aria-label="Note"\n',
  '      input bind=note aria-label="Note"\n      text `Noted: ${note}`\n      button "Leave" press=leave\n      text "End" margin-top=3000\n')
  .replace('    save = save\n', '    save = save\n    leave = leave\n')
  .replace('component Contact:\n', 'component Contact:\n  inject:\n    leave: action()\n');

const path = page => new URL(page.url()).pathname;
const shows = (page, name) => page.getByRole('heading', {name, exact: true}).waitFor();
const entries = page => page.evaluate(() => [navigation.currentEntry.index, navigation.entries().length]);
// Holds the reply to a save until the test asks for it.
async function drafted(page, url = '/documents/7') {
  let answer;
  const asked = new Promise(resolve => answer = resolve);
  const headers = {'access-control-allow-origin': '*', 'access-control-allow-headers': '*'};
  await page.route('https://mail.example/documents', async route => {
    if (route.request().method() === 'OPTIONS') return route.fulfill({status: 204, headers});
    await asked;
    await route.fulfill({status: 200, headers, contentType: 'application/json', body: '{"id":"7"}'});
  });
  await page.getByRole('link', {name: 'New draft'}).click();
  await page.getByLabel('Message').fill('Lunch on Friday');
  const answered = page.waitForResponse(reply => reply.url().endsWith('/documents') && reply.request().method() === 'POST');
  await page.getByRole('button', {name: 'Save'}).click();
  return async () => {
    answer();
    await (await answered).finished();
    // The current entry records the stack, and the covered address shows nowhere else.
    await page.waitForFunction(url => {
      const visit = navigation.currentEntry.getState().router.stack.at(-2);
      return visit[2] + (visit[5] && '#' + visit[5]) === url;
    }, url);
  };
}
const contact = async page => {
  await page.getByRole('link', {name: 'Contact'}).click();
  await shows(page, 'Contact');
};

published('Back shows the document that a covered draft became, and Forward the contact', 'covered', source, '/', async page => {
  const answer = await drafted(page);
  await contact(page);
  await page.getByLabel('Note').fill('Call at six');
  await settled(page);
  await page.evaluate(() => scrollTo(0, 400));
  const before = await entries(page);
  await answer();
  expect(path(page)).toBe('/contact');
  expect(await page.getByLabel('Note').inputValue()).toBe('Call at six');
  expect(await page.evaluate(() => scrollY)).toBe(400);
  expect(await entries(page)).toEqual(before);

  await page.goBack();
  await shows(page, 'Document 7');
  expect(path(page)).toBe('/documents/7');
  expect(await page.getByRole('heading', {name: 'Draft'}).count()).toBe(0);
  await page.goForward();
  await shows(page, 'Contact');
  expect(path(page)).toBe('/contact');
  await page.goBack();
  await shows(page, 'Document 7');
  await page.reload();
  await shows(page, 'Document 7');
  await page.goBack();
  await shows(page, 'Inbox');
  expect(path(page)).toBe('/');
});

published('the app goes back to the document and leaves no entry of the draft', 'covered-action', source, '/', async page => {
  const answer = await drafted(page);
  await contact(page);
  const [at, length] = await entries(page);
  await answer();
  await page.getByRole('button', {name: 'Leave'}).click();
  await shows(page, 'Document 7');
  await page.waitForFunction(() => location.pathname === '/documents/7');
  expect(await entries(page)).toEqual([at - 1, length]);
  await page.goBack();
  await shows(page, 'Inbox');
});

published('a reload of the contact still goes back to the document', 'covered-reload', source, '/', async page => {
  const answer = await drafted(page);
  await contact(page);
  await answer();
  await page.reload();
  // The heading is in the document before the app runs, and only the app repeats the note.
  await page.getByLabel('Note').fill('Call at six');
  await page.getByText('Noted: Call at six').waitFor();
  await page.goBack();
  await shows(page, 'Document 7');
  expect(path(page)).toBe('/documents/7');
});

published('a late save leaves a later draft alone', 'covered-late', source, '/', async page => {
  let answer = await drafted(page);
  await page.goBack();
  await shows(page, 'Inbox');
  await page.getByRole('link', {name: 'New draft'}).click();
  await page.getByLabel('Message').fill('Another');
  await contact(page);
  const reply = page.waitForResponse(reply => reply.request().method() === 'POST');
  answer().catch(() => {});
  await (await reply).finished();
  await page.goBack();
  await shows(page, 'Draft');
  expect(path(page)).toBe('/draft');
  expect(await page.getByLabel('Message').inputValue()).toBe('Another');
});

// The draft and the document are taller than the window, and the link to the contact is at their end.
const tall = replace(replace(source, '      link "Contact" href=path("contact")\n',
  '      link "Contact" href=path("contact") margin-top=3000\n'),
'      h1 `Document ${id}`\n', '      h1 `Document ${id}`\n      link "Contact" href=path("contact") margin-top=3000\n');
// The draft has a scroll box of its own.
const boxed = replace(tall, '      button "Save" press=save(text)\n',
  '      button "Save" press=save(text)\n      column height=40 overflow="auto":\n        text "Notes" margin-bottom=100\n');
const blurs = replace(replace(boxed, 'aria-label="Message"\n', 'aria-label="Message" blur=left\n'),
  '  state text = ""\n', '  state text = ""\n  state visits = 0\n  action left:\n    visits = visits + 1\n');
// Enough text for a release to load each route from a file of its own.
const split = blurs.replace(/(      (?:h1 "Inbox"|h1 "Draft"|h1 `Document \$\{id\}`|h1 "Contact")\n)/g,
  (line, title) => title + prose.replaceAll('        text "', '      text "' + title.trim().slice(3, 6).replace(/\W/g, '')) + '\n');
const hello = JSON.parse(readFileSync(join(import.meta.dir, '../../apps/hello/app.json'), 'utf8'));
const shell = {'app.json': JSON.stringify({...hello, web_routes: {client_shell: true}})};
const back = {
  browser: page => page.goBack(),
  app: page => page.getByRole('button', {name: 'Leave'}).click(),
};
// Follows the link at the end of the draft, and returns how far down the page that was.
async function followed(page) {
  await page.getByRole('link', {name: 'Contact'}).scrollIntoViewIfNeeded();
  const place = await page.evaluate(() => scrollY);
  await contact(page);
  return place;
}
const settled = page => page.evaluate(() => new Promise(done => {
  let frames = 10;
  const next = () => frames-- ? requestAnimationFrame(next) : done([scrollY, document.activeElement?.textContent]);
  next();
}));

const kinds = [['plain', tall, {}], ['box', boxed, {}], ['blur', blurs, {}], ['shell', boxed, shell], ['split', split, {}]];
for (const [kind, app, files] of kinds)
  for (const [way, leave] of Object.entries(back))
    published(`the document opens at its start (${kind}, ${way})`, `covered-start-${kind}-${way}`, app, '/', async page => {
      const answer = await drafted(page);
      const place = await followed(page);
      expect(place).toBeGreaterThan(1000);
      await answer();
      await leave(page);
      await shows(page, 'Document 7');
      await page.waitForFunction(() => location.pathname === '/documents/7');
      expect(await settled(page)).toEqual([0, 'Document 7']);
    }, [], files);

// The saved draft has an address of its own, and keeps its visit unless `saved` identifies it.
const queried = app => replace(replace(replace(app, 'draft "/draft" Draft', 'draft "/draft" ?saved: string = "" Draft'),
  'path("document", reply.id)', 'path("draft", saved=reply.id)'), 'component Draft:\n', 'component Draft(saved: string):\n');
// The same component shows both visits, so a control of the old one has its like in the new one.
const identity = replace(queried(boxed), '?saved: string = ""', '?saved: string = "" identity');
for (const [way, leave] of Object.entries(back))
  published(`another visit of the same page opens at its start (${way})`, `covered-identity-${way}`, identity, '/', async page => {
    const answer = await drafted(page, '/draft?saved=7');
    expect(await followed(page)).toBeGreaterThan(1000);
    await answer();
    await leave(page);
    await shows(page, 'Draft');
    await page.waitForFunction(() => location.search === '?saved=7');
    expect(await page.getByLabel('Message').inputValue()).toBe('');
    expect(await settled(page)).toEqual([0, 'Draft']);
  });
const notes = page => page.getByText('Notes', {exact: true}).locator('..');
for (const [kind, app, files] of kinds)
  for (const [way, leave] of Object.entries(back))
    published(`a draft that keeps its visit keeps its text, place and focus (${kind}, ${way})`, `covered-same-${kind}-${way}`, queried(app), '/', async page => {
      const answer = await drafted(page, '/draft?saved=7');
      if (kind !== 'plain') await notes(page).evaluate(box => box.scrollTo(0, 30));
      const place = await followed(page);
      await answer();
      await leave(page);
      await shows(page, 'Draft');
      await page.waitForFunction(() => location.search === '?saved=7');
      expect(await page.getByLabel('Message').inputValue()).toBe('Lunch on Friday');
      expect(await settled(page)).toEqual([place, 'Contact']);
      if (kind !== 'plain') expect(await notes(page).evaluate(box => box.scrollTop)).toBe(30);
    }, [], files);

const closes = replace(replace(source, 'component Document(id: string):\n', 'component Document(id: string):\n  inject:\n    leave: action()\n'),
  '      h1 `Document ${id}`\n', '      h1 `Document ${id}`\n      button "Close" press=leave\n');
published('Back passes a history entry that records no page', 'covered-bare', closes, '/', async page => {
  await page.getByRole('link', {name: 'New draft'}).click();
  await shows(page, 'Draft');
  await page.goBack();
  await shows(page, 'Inbox');
  await page.evaluate(() => {
    const {router, ...state} = navigation.currentEntry.getState();
    navigation.updateCurrentEntry({state});
  });
  const answer = await drafted(page);
  await contact(page);
  await answer();
  await page.getByRole('button', {name: 'Leave'}).click();
  await shows(page, 'Document 7');
  await page.waitForFunction(() => location.pathname === '/documents/7');
  await page.getByRole('button', {name: 'Close'}).click();
  await page.waitForFunction(() => location.pathname === '/');
  await shows(page, 'Inbox');
});

const again = (move, url) => replace(replace(replace(source, '  action leave:\n',
  `  action again(url: string):\n    nav = ${move}\n  action leave:\n`),
  '    leave = leave\n', '    leave = leave\n    again = again\n'),
'  inject:\n    leave: action()\n', '  inject:\n    leave: action()\n    again: action(string)\n')
  .replace('      button "Leave" press=leave\n', `      button "Leave" press=leave\n      button "Again" press=again("${url}")\n`);
const stale = again('replaceCovered(nav, 99, url)', '/documents/8');
const unknown = again('replace(nav, url)', '/absent');
for (const [name, program] of [['a stale visit', stale], ['an unknown route', unknown]])
  published(`a call with ${name} leaves the history entry as it is`, name.replaceAll(' ', '-'), program, '/', async page => {
    await page.getByRole('link', {name: 'New draft'}).click();
    await contact(page);
    await settled(page);
    await page.evaluate(() => scrollTo(0, 400));
    const state = () => page.evaluate(() => navigation.currentEntry.getState());
    const before = await state();
    await page.getByRole('button', {name: 'Again'}).evaluate(button => button.click());
    await settled(page);
    expect(await state()).toEqual(before);
  });

const router = page => page.evaluate(() => navigation.currentEntry.getState().router);
const fragment = replace(source, 'path("document", reply.id)', '"/draft#saved"');
const restored = replace(replace(again('replaceCovered(nav, draftVisit, url)', '/draft'),
  'path("document", reply.id)', '"/draft#saved"'),
  '      h1 "Draft"', '      h1 "Draft"\n      link "Details" href="#details"');
const onward = replace(source, '      button "Leave" press=leave',
  '      link "More" href=path("document", "8")\n      button "Leave" press=leave');
const tabs = `routes nav:
  tab inbox "/":
    draft "/draft"
    contact "/contact"
  tab settings "/settings"

component App:
  action follow(url: string):
    nav = go(nav, url)
  action settings:
    nav = select(nav, "settings")
  view:
    main navigationKey=top(nav).id.toString() navigate=follow:
      h1 top(nav).name
      link "Draft" href=path("draft")
      link "Contact" href=path("contact")
      button "Settings" press=settings
`;
const verbs = ['replaceCovered', 'replace', 'go', 'open', 'push', 'reset'];
const refused = `routes nav:
  inbox "/"
  draft "/draft"
  contact "/contact"

component App:
  state draftVisit = -1
  state attempts = 0
  state completed = 0
  action follow(url: string):
    nav = go(nav, url)
  action save:
    draftVisit = top(nav).id
    nav = push(nav, "/contact")
${verbs.map(verb => `  action try${verb}(url: string):
    attempts = attempts + 1
    nav = ${verb}(nav, ${verb === 'replaceCovered' ? 'draftVisit, ' : ''}url)
    completed = completed + 1`).join('\n')}
  view:
    main navigationKey=top(nav).id.toString() navigate=follow:
      h1 top(nav).name
      link "New draft" href=path("draft")
      button "Save" press=save
${verbs.map(verb => `      button "${verb}" press=try${verb}("/absent")`).join('\n')}
      text (attempts + completed).toString() testId="attempts"
`;
for (const engine of ['chromium', 'firefox', 'webkit']) for (const [mode, files] of [['plain', {}], ['shell', shell]]) {
  const check = (name, program, run) => published(`${engine} ${mode} ${name}`, `${engine}-${mode}-${name}`, program, '/', run, [], files, engine);
  check('covered-fragment', fragment, async (page, build) => {
    const answer = await drafted(page, '/draft#saved');
    const draft = (await router(page)).stack.at(-1);
    await contact(page);
    await answer();
    if (build === 'development') await page.reload();
    await page.goBack();
    await shows(page, 'Draft');
    expect(new URL(page.url()).hash).toBe('#saved');
    expect((await router(page)).stack.at(-1)).toEqual([...draft.slice(0, 5), 'saved']);
    await page.goForward();
    await shows(page, 'Contact');
    await page.reload();
    await page.goBack();
    await shows(page, 'Draft');
    expect(new URL(page.url()).hash).toBe('#saved');
  });
  check('covered-forward', onward, async (page, build) => {
    const answer = await drafted(page);
    await contact(page);
    await page.getByRole('link', {name: 'More'}).click();
    await shows(page, 'Document 8');
    const visit = (await router(page)).stack.at(-1);
    await page.goBack();
    await shows(page, 'Contact');
    await answer();
    const below = (await router(page)).stack;
    if (build === 'development') await page.reload();
    await page.goForward();
    await shows(page, 'Document 8');
    expect((await router(page)).stack).toEqual([...below, visit]);
    await page.reload();
    await page.goBack();
    await shows(page, 'Contact');
    await page.goBack();
    await shows(page, 'Document 7');
  });
  check('covered-restored', restored, async (page, build) => {
    const answer = await drafted(page, '/draft#saved');
    await contact(page);
    await answer();
    await page.getByRole('button', {name: 'Again'}).click();
    expect((await router(page)).stack.at(-2)[5]).toBe('');
    if (build === 'development') await page.reload();
    await page.goBack();
    await shows(page, 'Draft');
    await page.getByRole('link', {name: 'Details'}).click();
    expect(new URL(page.url()).hash).toBe('#details');
    expect((await router(page)).stack.at(-1)[5]).toBe('details');
  });
  check('tab-jump', tabs, async page => {
    await page.getByRole('link', {name: 'Draft'}).click();
    await shows(page, 'draft');
    const draft = await router(page);
    await page.getByRole('link', {name: 'Contact'}).click();
    await shows(page, 'contact');
    await page.getByRole('button', {name: 'Settings'}).click();
    await shows(page, 'settings');
    await page.evaluate(() => history.go(-2));
    await shows(page, 'draft');
    expect((await router(page)).tab).toBe('inbox');
    expect((await router(page)).stack).toEqual(draft.stack);
    await page.reload();
    await page.evaluate(() => history.go(2));
    await shows(page, 'settings');
    expect((await router(page)).tab).toBe('settings');
  });
  check('unmatched-replace', refused, async page => {
    await page.getByRole('link', {name: 'New draft'}).click();
    await page.getByRole('button', {name: 'Save'}).click();
    await shows(page, 'contact');
    const before = await router(page);
    for (const reload of [false, true]) {
      if (reload) await page.reload();
      const counts = [];
      for (const label of verbs) {
        await page.getByRole('button', {name: label, exact: true}).click();
        counts.push(await page.getByTestId('attempts').textContent());
        expect(await router(page)).toEqual(before);
      }
      expect(counts).toEqual(['2', '4', '6', '8', '10', '12']);
    }
  });
  check('covered-skip', source, async page => {
    const answer = await drafted(page);
    await contact(page);
    await answer();
    const saved = (await router(page)).stack;
    await page.evaluate(() => history.go(-2));
    await shows(page, 'Inbox');
    await page.reload();
    await page.goForward();
    await shows(page, 'Document 7');
    expect((await router(page)).stack).toEqual(saved.slice(0, -1));
    await page.goForward();
    await shows(page, 'Contact');
    expect((await router(page)).stack).toEqual(saved);
  });
  for (const way of ['outside', 'return', 'early']) check('covered-' + way, source, async page => {
    const answer = await drafted(page);
    await contact(page);
    await answer();
    const saved = (await router(page)).stack;
    if (way !== 'early') {
      await leaveSite(page);
      if (way === 'outside') await page.evaluate(() => history.go(-2));
      else {
        await page.goBack();
        await shows(page, 'Contact');
        await page.goBack();
      }
    } else {
      const release = holdScripts();
      try {
        await page.reload({waitUntil: 'commit'});
        // The page goes back itself: `goBack` asks the browser for its history,
        // which fails while the reload still replaces the page's process.
        await Promise.all([
          page.waitForURL(url => url.pathname !== '/contact', {waitUntil: 'commit'}),
          page.evaluate(() => history.back()),
        ]);
      } finally {
        release();
      }
    }
    await shows(page, 'Document 7');
    expect(path(page)).toBe('/documents/7');
    expect((await router(page)).stack).toEqual(saved.slice(0, -1));
    await page.goForward();
    await shows(page, 'Contact');
    expect((await router(page)).stack).toEqual(saved);
    await page.goto(new URL('/draft', page.url()).href);
    await shows(page, 'Draft');
    expect(path(page)).toBe('/draft');
  });
}

// A link alone can change the covered page. On return the page must recover the
// visit before another gesture, even when each view has its own module.
const requested = `routes nav:
  inbox "/"
  draft "/draft"
  contact "/contact" render=request
  document "/documents/:id"

component App:
  action follow(url: string):
    let next = go(nav, url)
    nav = (url == "/contact" ? replaceCovered(next, top(nav).id, "/documents/7") : next)
  view:
    column navigationKey=top(nav).id.toString() navigate=follow:
${['inbox', 'draft', 'contact', 'document'].map((name, i) => `      if top(nav).name == "${name}":
        h1 "${name}"
        link "Next" href="${['/draft', '/contact', '/', '/'][i]}"
${prose.replaceAll('Paragraph', name)}`).join('\n')}
`;
async function leaveSite(page) {
  await page.route('https://away.example/', route => route.fulfill({contentType: 'text/html', body: 'Away'}));
  await page.goto('https://away.example/');
}
for (const [engine, kind] of [
  ['chromium', 'request'], ['firefox', 'request'], ['webkit', 'request'], ['webkit', 'lazy'],
]) {
  const name = engine + ' covered-' + kind;
  const program = kind === 'lazy' ? requested.replace(' render=request', '') : requested;
  published(name, name, program, '/', async page => {
    for (const dest of ['draft', 'contact']) {
      await page.getByRole('link', {name: 'Next'}).click();
      await shows(page, dest);
    }
    const saved = (await router(page)).stack;
    expect(saved.at(-2)[2]).toBe('/documents/7');
    if (engine === 'webkit') {
      await leaveSite(page);
      await page.goBack();
      await shows(page, 'contact');
    }
    await page.goBack();
    await shows(page, 'document');
    expect(path(page)).toBe('/documents/7');
    expect((await router(page)).stack).toEqual(saved.slice(0, -1));
  }, [], {}, engine);
}

const twice = again('replaceCovered(nav, previous, url)', '/documents/8')
  .replace('  action again', '  derive previous = match stack(nav).at(-2) { case some(e) => e.id, case none => -1 }\n  action again');
for (const [mode, files] of [['plain', {}], ['shell', shell]]) {
  const name = 'webkit ' + mode + ' covered-twice';
  published(name, name, twice, '/', async page => {
    const answer = await drafted(page);
    await contact(page);
    await answer();
    await leaveSite(page);
    await page.goBack();
    await shows(page, 'Contact');
    await page.getByRole('button', {name: 'Again'}).click();
    const saved = (await router(page)).stack;
    expect(saved.at(-2)[2]).toBe('/documents/8');
    await page.goto('https://away.example/');
    await page.evaluate(() => history.go(-2));
    await shows(page, 'Document 8');
    expect(path(page)).toBe('/documents/8');
    expect((await router(page)).stack).toEqual(saved.slice(0, -1));
  }, [], files, 'webkit');
}
