// LLP 1212 D1: `replaceCovered` changes a page under the current one, whose history entry keeps
// the old address until the person arrives at it.
import {expect} from 'bun:test';
import {readFileSync} from 'node:fs';
import {join} from 'node:path';
import {prose, publishedPages} from './support/published-pages.mjs';

const {published} = publishedPages();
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
    await page.waitForFunction(url => navigation.currentEntry.getState().router.stack.at(-2)[2] === url, url);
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

const idle = replace(replace(replace(source, '  action leave:\n', '  action again:\n    nav = replaceCovered(nav, 99, path("document", "8"))\n  action leave:\n'),
  '    leave = leave\n', '    leave = leave\n    again = again\n'),
'  inject:\n    leave: action()\n', '  inject:\n    leave: action()\n    again: action()\n')
  .replace('      button "Leave" press=leave\n', '      button "Leave" press=leave\n      button "Again" press=again\n');
published('a call that changes nothing leaves the history entry as it is', 'covered-idle', idle, '/', async page => {
  await page.getByRole('link', {name: 'New draft'}).click();
  await contact(page);
  const state = () => page.evaluate(() => JSON.stringify(navigation.currentEntry.getState()));
  await page.evaluate(() => scrollTo(0, 400));
  const before = await state();
  await page.evaluate(() => [...document.querySelectorAll('button')].find(b => b.textContent === 'Again').click());
  await settled(page);
  expect(await state()).toBe(before);
});
