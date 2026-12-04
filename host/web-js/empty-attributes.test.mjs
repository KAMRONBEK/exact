// Issue #2780 (landing 1): empty string ARIA attributes and HTML field hints are omitted from
// mounted, updated and served DOM, Chromium exposes no bogus 0 slider value, and adoption makes
// no attribute writes.
import { expect } from 'bun:test';
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { need } from '../../scripts/coverage.mjs';
import { chromium, suiteBrowser } from '../../scripts/agent-launch.mjs';
import { renderedPages } from './rendered-pages.mjs';

const chromeTest = need('chrome', chromium().unavailable);
const HINTS = ['spellcheck', 'autocapitalize', 'autocorrect', 'enterkeyhint', 'inputmode'];
// Every attribute `omits_empty` omits: [testId, DOM attr, agent tree prop (null if unmapped on main), filled value].
const OMITTED_TABLE = [
  ['list', 'aria-activedescendant', 'accessibilityActiveDescendant', 'apple'],
  ['link', 'aria-current', 'accessibilityCurrent', 'page'],
  ['save', 'aria-keyshortcuts', 'accessibilityKeyShortcuts', 'Control+S'],
  ['slider', 'aria-valuenow', 'accessibilityValueNow', '42'],
  ['extra', 'aria-valuemin', 'accessibilityValueMin', '1'],
  ['extra', 'aria-valuemax', 'accessibilityValueMax', '9'],
  ['extra', 'aria-valuetext', 'accessibilityValueText', 'half'],
  ['extra', 'aria-description', 'accessibilityHint', 'Details'],
  ['extra', 'aria-describedby', null, 'apple'],
  ['extra', 'aria-live', 'accessibilityLive', 'polite'],
  ['extra', 'aria-pressed', 'accessibilityPressed', 'true'],
  ['extra', 'aria-haspopup', null, 'menu'],
  ['extra', 'aria-sort', 'accessibilitySort', 'ascending'],
  ['extra', 'aria-actions', null, 'act'],
  ['field', 'spellcheck', null, 'false'],
  ['field', 'autocapitalize', null, 'words'],
  ['field', 'autocorrect', null, 'off'],
  ['field', 'enterkeyhint', null, 'search'],
  ['field', 'inputmode', null, 'tel'],
];
const OMITTED_GLOBAL = OMITTED_TABLE.map(([, attr]) => attr).filter(a => a !== 'aria-valuemin' && a !== 'aria-valuemax');
const ABSENT_HINTS = Object.fromEntries(HINTS.map(n => [n, null]));

const SOURCE = `routes nav
  home "/" render=build activate=idle

component Repro
  state on = false
  state now = ""
  state empty = ""
  state fresh = false
  action fill
    on = true
    now = "42"
  action zero
    now = "0"
  action clear
    on = false
    now = ""
  action mountFresh
    fresh = true
  view
    column
      column role="listbox" aria-label="Fruits" tabindex=0 aria-activedescendant=(on ? "apple" : "") testId="list"
        text "Apple" id="apple" role="option" aria-selected=false testId="apple"
      link href="/" aria-current=(on ? "page" : "") testId="link"
        text "Home"
      button "Save" id="act" aria-keyshortcuts=(on ? "Control+S" : "") press=fill testId="save"
      text "No value yet" role="slider" aria-label="Volume" aria-valuemin=0 aria-valuemax=100 aria-valuenow=now tabindex=0 testId="slider"
      box role="progressbar" aria-label="Loading" aria-valuemin=0 aria-valuemax=100 aria-valuenow=now width=100 height=8 testId="progress"
      column role="tree" aria-label="Files"
        text "notes.txt" role="treeitem" aria-expanded=false tabindex=0 testId="leaf"
      input value="" aria-label="Phone" spellcheck=(on ? "false" : "") autocapitalize=(on ? "words" : "") autocorrect=(on ? "off" : "") enterkeyhint=(on ? "search" : "") inputmode=(on ? "tel" : "") testId="field"
      button "More" aria-valuemin=(on ? "1" : "") aria-valuemax=(on ? "9" : "") aria-valuetext=(on ? "half" : "") aria-description=(on ? "Details" : "") aria-describedby=(on ? "apple" : "") aria-live=(on ? "polite" : "") aria-pressed=(on ? "true" : "") aria-haspopup=(on ? "menu" : "") aria-sort=(on ? "ascending" : "") aria-actions=(on ? "act" : "") testId="extra"
      input value="" aria-label="Literal" spellcheck="" autocapitalize="" autocorrect="" enterkeyhint="" inputmode="" aria-activedescendant="" aria-current="" aria-keyshortcuts="" aria-valuenow="" aria-valuemin="" aria-valuemax="" aria-valuetext="" aria-description="" aria-describedby="" aria-live="" aria-pressed="" aria-haspopup="" aria-sort="" aria-actions="" testId="literal"
      link href="/" aria-current="" testId="literal-link"
        text "Static"
      column writingsuggestions=false
        input value="" aria-label="SuggestBound" writingsuggestions=empty aria-invalid=empty testId="kept-bound"
        input value="" aria-label="SuggestLiteral" writingsuggestions="" testId="kept-literal"
      image "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='1' height='1'/%3E" width=1 height=1 alt="" testId="decor"
      if fresh
        input value="" aria-label="Fresh" spellcheck=(on ? "false" : "") autocapitalize=(on ? "words" : "") autocorrect=(on ? "off" : "") enterkeyhint=(on ? "search" : "") inputmode=(on ? "tel" : "") aria-activedescendant=(on ? "apple" : "") aria-valuenow=now testId="fresh"
      button "Zero" press=zero testId="zero"
      button "Clear" press=clear testId="clear"
      button "Fresh" press=mountFresh testId="mount-fresh"
`;

function watchAttributes() {
  const writes = (globalThis.__attrWrites = {});
  const record = records => {
    const root = document.getElementById('exact-root');
    for (const m of records) if (m.type === 'attributes' && m.target !== root) {
      const key = `${m.target.dataset?.testid ?? m.target.localName}:${m.attributeName}`;
      writes[key] = (writes[key] ?? 0) + 1;
    }
  };
  document.addEventListener('readystatechange', () => {
    if (document.readyState !== 'interactive') return;
    const root = document.getElementById('exact-root');
    globalThis.__startedBefore = globalThis.exact?.ready === true;
    globalThis.__served = Object.fromEntries([...root.querySelectorAll('[data-testid]')].map(e => [e.dataset.testid, e]));
    const obs = new MutationObserver(record);
    obs.observe(root, { subtree: true, attributes: true });
    globalThis.__drainWrites = () => { record(obs.takeRecords()); return writes; };
  });
}

chromeTest('empty ARIA and field hint attributes are omitted, toggle live, and adopt without writes', async () => {
  await renderedPages(SOURCE, async (_, html, dist) => {
    const pageHtml = html('');
    const rootHtml = pageHtml.slice(pageHtml.indexOf('<div id="exact-root">'), pageHtml.indexOf('<script type="application/vnd.exact.checkpoint"'));
    for (const attr of OMITTED_GLOBAL) expect(rootHtml).not.toContain(attr);
    for (const kept of ['aria-expanded="false"', 'aria-selected="false"', 'aria-valuemin="0"', 'aria-valuemax="100"']) expect(rootHtml).toContain(kept);
    const tagOf = id => rootHtml.match(new RegExp(`<[^>]*data-testid="${id}"[^>]*>`))?.[0] ?? '';
    for (const [, attr] of OMITTED_TABLE) {
      expect(tagOf('extra')).not.toContain(attr);
      expect(tagOf('literal')).not.toContain(attr);
    }
    expect(tagOf('kept-bound')).toContain('aria-invalid');
    expect(tagOf('kept-bound')).toContain('writingsuggestions');
    expect(tagOf('kept-literal')).toContain('writingsuggestions');

    const server = Bun.serve({ hostname: '127.0.0.1', port: 0, fetch(req) {
      return new Response(Bun.file(resolve(dist, new URL(req.url).pathname.slice(1) || 'index.html')));
    } });
    const browser = await suiteBrowser();
    try {
      const page = await browser.newPage();
      await page.addInitScript(watchAttributes);
      await page.goto(server.url.href);
      await page.waitForFunction(() => globalThis.exact?.ready === true, null, { timeout: 10000 });
      await page.evaluate(() => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r))));
      expect(await page.evaluate(() => ({
        startedBefore: globalThis.__startedBefore,
        adopted: globalThis.exact?.ready === true && globalThis.exact?.views instanceof Map,
        reusedList: globalThis.__served?.list !== null && document.querySelector('[data-testid="list"]') === globalThis.__served.list,
        reusedField: globalThis.__served?.field !== null && document.querySelector('[data-testid="field"]') === globalThis.__served.field,
        writes: globalThis.__drainWrites(),
      }))).toEqual({ startedBefore: false, adopted: true, reusedList: true, reusedField: true, writes: {} });

      const readAria = id => page.evaluate(t => Object.fromEntries([...document.querySelector(`[data-testid="${t}"]`).attributes].filter(a => a.name.startsWith('aria-')).map(a => [a.name, a.value])), id);
      const readHints = id => page.evaluate(([t, names]) => Object.fromEntries(names.map(n => [n, document.querySelector(`[data-testid="${t}"]`).getAttribute(n)])), [id, HINTS]);
      const readAgentProps = () => page.evaluate(async () => {
        const read = (globalThis.__readAgent ??= await globalThis.exact.attachReads());
        return Object.fromEntries((await read({ op: 'tree' })).nodes.filter(n => n.props?.testId).map(n => [n.props.testId, n.props]));
      });
      const checkOmittedTable = async filled => {
        const [{ dom, literal }, agent] = await Promise.all([
          page.evaluate(rows => {
            const lit = document.querySelector('[data-testid="literal"]');
            return {
              dom: rows.map(([id, attr]) => [id, attr, document.querySelector(`[data-testid="${id}"]`)?.getAttribute(attr) ?? null]),
              literal: rows.map(([, attr]) => [attr, lit?.getAttribute(attr) ?? null]),
            };
          }, OMITTED_TABLE),
          readAgentProps(),
        ]);
        for (let i = 0; i < OMITTED_TABLE.length; i++) {
          const [id, attr, prop, value] = OMITTED_TABLE[i];
          expect(dom[i], `dom ${id} ${attr}`).toEqual([id, attr, filled ? value : null]);
          expect(literal[i], `dom literal ${attr}`).toEqual([attr, null]);
          if (prop) {
            expect(agent[id]?.[prop], `agent ${id}.${prop}`).toBe(filled ? value : undefined);
            expect(agent.literal?.[prop], `agent literal.${prop}`).toBeUndefined();
          }
        }
        expect(agent['literal-link']?.accessibilityCurrent).toBeUndefined();
        return agent;
      };
      const axValue = async (role, name) => {
        const cdp = await page.context().newCDPSession(page);
        try { return (await cdp.send('Accessibility.getFullAXTree')).nodes.find(n => n.role?.value === role && n.name?.value === name)?.value?.value ?? null; }
        finally { await cdp.detach(); }
      };

      await checkOmittedTable(false);
      expect(await readAria('list')).toEqual({ 'aria-label': 'Fruits' });
      expect(await readAria('link')).toEqual({});
      expect(await readAria('save')).toEqual({});
      expect(await readAria('slider')).toEqual({ 'aria-label': 'Volume', 'aria-valuemin': '0', 'aria-valuemax': '100' });
      expect(await readAria('leaf')).toEqual({ 'aria-expanded': 'false' });
      expect(await readHints('field')).toEqual(ABSENT_HINTS);
      expect(await readAria('literal')).toEqual({ 'aria-label': 'Literal' });
      expect(await readHints('literal')).toEqual(ABSENT_HINTS);
      expect(await readAria('literal-link')).toEqual({});
      expect(await page.evaluate(() => {
        const bound = document.querySelector('[data-testid="kept-bound"]');
        const lit = document.querySelector('[data-testid="kept-literal"]');
        return {
          invalidAttr: bound.getAttribute('aria-invalid'),
          invalidMatches: bound.matches('[aria-invalid]'),
          wsBoundAttr: bound.getAttribute('writingsuggestions'),
          wsBoundEffective: bound.writingSuggestions,
          wsLitAttr: lit.getAttribute('writingsuggestions'),
          wsLitEffective: lit.writingSuggestions,
        };
      })).toEqual({
        invalidAttr: '',
        invalidMatches: true,
        wsBoundAttr: '',
        wsBoundEffective: 'true',
        wsLitAttr: '',
        wsLitEffective: 'true',
      });
      expect(await page.evaluate(() => { const i = document.querySelector('[data-testid="decor"]'); return [i.hasAttribute('alt'), i.getAttribute('alt')]; })).toEqual([true, '']);
      expect(await axValue('slider', 'Volume')).toBe(50);
      expect(await axValue('progressbar', 'Loading')).toBeNull();

      await page.locator('[data-testid="mount-fresh"]').click();
      await page.waitForSelector('[data-testid="fresh"]');
      expect(await readAria('fresh')).toEqual({ 'aria-label': 'Fresh' });
      expect(await readHints('fresh')).toEqual(ABSENT_HINTS);
      const freshAgent = (await readAgentProps()).fresh;
      for (const prop of ['accessibilityActiveDescendant', 'accessibilityValueNow']) {
        expect(freshAgent?.[prop], `agent fresh.${prop}`).toBeUndefined();
      }

      await page.locator('[data-testid="save"]').click();
      await page.waitForFunction(() => document.querySelector('[data-testid="list"]')?.getAttribute('aria-activedescendant') === 'apple');
      await checkOmittedTable(true);
      expect(await readAria('list')).toEqual({ 'aria-label': 'Fruits', 'aria-activedescendant': 'apple' });
      expect(await readAria('link')).toEqual({ 'aria-current': 'page' });
      expect(await readAria('save')).toEqual({ 'aria-keyshortcuts': 'Control+S' });
      expect(await readAria('slider')).toEqual({ 'aria-label': 'Volume', 'aria-valuemin': '0', 'aria-valuemax': '100', 'aria-valuenow': '42' });
      expect(await readHints('field')).toEqual({ spellcheck: 'false', autocapitalize: 'words', autocorrect: 'off', enterkeyhint: 'search', inputmode: 'tel' });
      expect([await axValue('slider', 'Volume'), await axValue('progressbar', 'Loading')]).toEqual([42, 42]);

      await page.locator('[data-testid="zero"]').click();
      await page.waitForFunction(() => document.querySelector('[data-testid="slider"]')?.getAttribute('aria-valuenow') === '0');
      expect((await readAgentProps()).slider?.accessibilityValueNow).toBe('0');
      expect([await axValue('slider', 'Volume'), await axValue('progressbar', 'Loading')]).toEqual([0, 0]);

      await page.locator('[data-testid="clear"]').click();
      await page.waitForFunction(() => !document.querySelector('[data-testid="list"]')?.hasAttribute('aria-activedescendant'));
      await checkOmittedTable(false);
      expect(await readAria('list')).toEqual({ 'aria-label': 'Fruits' });
      expect(await readAria('link')).toEqual({});
      expect(await readAria('save')).toEqual({});
      expect(await readAria('slider')).toEqual({ 'aria-label': 'Volume', 'aria-valuemin': '0', 'aria-valuemax': '100' });
      expect(await readHints('field')).toEqual(ABSENT_HINTS);
      expect([await axValue('slider', 'Volume'), await axValue('progressbar', 'Loading')]).toEqual([50, null]);
      await page.close();
    } finally { await browser.close(); server.stop(true); }
  }, {}, {}, 'js');
}, 180_000);

const MARKDOWN_SOURCE = `routes nav
  home "/" render=build activate=idle

component Repro
  state on = false
  action fill
    on = true
  action clear
    on = false
  view
    column autocorrect="off" spellcheck="false"
      textarea value="hello" markup="markdown" autocorrect=(on ? "off" : "") spellcheck=(on ? "false" : "") autocapitalize=(on ? "words" : "") testId="md"
      button "Fill" press=fill testId="fill"
      button "Clear" press=clear testId="clear"
`;

chromeTest('Markdown editor preserves absent field hints on install and after clearing so ancestor settings apply', async () => {
  await renderedPages(MARKDOWN_SOURCE, async (_, html, dist) => {
    const pageHtml = html('');
    const textareaTag = pageHtml.match(/<textarea[^>]*>/)?.[0] ?? '';
    for (const attr of ['autocorrect', 'spellcheck', 'autocapitalize']) expect(textareaTag).not.toContain(attr);

    const server = Bun.serve({ hostname: '127.0.0.1', port: 0, fetch(req) {
      return new Response(Bun.file(resolve(dist, new URL(req.url).pathname.slice(1) || 'index.html')));
    } });
    const browser = await suiteBrowser();
    try {
      const page = await browser.newPage();
      await page.goto(server.url.href);
      await page.waitForFunction(() => globalThis.exact?.ready === true && !!document.querySelector('[data-testid="md"]')?.exactMarkup, null, { timeout: 10000 });
      const read = () => page.evaluate(() => {
        const el = document.querySelector('[data-testid="md"]');
        return {
          autocorrect: el.getAttribute('autocorrect'),
          spellcheck: el.getAttribute('spellcheck'),
          autocapitalize: el.getAttribute('autocapitalize'),
          writingsuggestions: el.getAttribute('writingsuggestions'),
          effectiveSpellcheck: el.spellcheck,
        };
      });
      expect(await read()).toEqual({
        autocorrect: null, spellcheck: null, autocapitalize: null, writingsuggestions: null, effectiveSpellcheck: false,
      });
      await page.locator('[data-testid="fill"]').click();
      await page.waitForFunction(() => document.querySelector('[data-testid="md"]')?.getAttribute('autocorrect') === 'off');
      expect(await read()).toEqual({
        autocorrect: 'off', spellcheck: 'false', autocapitalize: 'words', writingsuggestions: null, effectiveSpellcheck: false,
      });
      await page.locator('[data-testid="clear"]').click();
      await page.waitForFunction(() => document.querySelector('[data-testid="md"]')?.getAttribute('autocorrect') === null);
      expect(await read()).toEqual({
        autocorrect: null, spellcheck: null, autocapitalize: null, writingsuggestions: null, effectiveSpellcheck: false,
      });
      await page.close();
    } finally { await browser.close(); server.stop(true); }
  }, {}, {}, 'js');
}, 180_000);

const EXCLUSION_SOURCE = `routes nav
  home "/" render=build activate=idle

component Repro
  state empty = ""
  view
    column navigationBack="nav" navigationKey="sheet"
      row role="tablist" aria-orientation=empty testId="tablist"
        button role="tab" aria-controls=empty testId="empty-tab"
          text "First"
        button role="tab" aria-controls="panel-b" aria-selected=true testId="second-tab"
          text "Second"
      column role="tabpanel" id=empty testId="empty-panel"
        column navigationKey="first"
          text "First route"
      column role="tabpanel" id="panel-b" testId="second-panel"
        column navigationKey="base"
          header
            h1 "Base"
        column navigationKey="sheet" navigationPresentation="modal" aria-labelledby=empty testId="sheet"
          header
            h2 "Sheet Title" id="sheet-heading"
          button "Action" aria-label=empty testId="empty-label"
`;

// Recorded on main (110d84b0a8) before empty-attribute omission.
const MAIN_SERVED_ROOT = `<div id="exact-root"><div class="c1" data-exact-f="4229" navigationBack="nav" navigationKey="sheet" data-site="0" data-exact-policy data-exact-paint="[4261,null]" style="isolation:isolate;"><div class="c2" data-exact-f="4096" data-testid="tablist" role="tablist" data-site="1" aria-orientation><button class="c3" data-button-style="bordered" data-exact-f="28672" data-native data-testid="empty-tab" role="tab" type="button" data-site="2" aria-controls><span class="c4" data-exact-f="2048" data-exact-text data-site="3">First</span></button><button class="c3" aria-controls="panel-b" aria-selected="true" data-button-style="bordered" data-exact-f="28672" data-native data-testid="second-tab" role="tab" type="button" data-site="4"><span class="c4" data-exact-f="2048" data-exact-text data-site="5">Second</span></button></div><div class="c5" data-exact-f="4096" data-testid="empty-panel" role="tabpanel" data-site="6" id data-exact-paint="[4128,null]" inert style="visibility:hidden;"><!----><div class="c6" data-exact-f="4097" navigationKey="first" data-site="7" data-exact-unbuilt></div><!----></div><div class="c5" data-exact-f="4096" data-testid="second-panel" id="panel-b" role="tabpanel" data-site="9" data-exact-paint="[4128,null]" style="isolation:isolate;"><!----><div class="c1" data-exact-f="4097" navigationKey="base" data-site="10" inert><header data-exact-f="0" data-site="11" data-exact-bar><h1 class="c8" aria-level="1" data-exact-f="2048" data-exact-text data-fontshorthand="true" role="heading" data-site="12">Base</h1></header></div><div class="c9" data-exact-f="4101" data-testid="sheet" navigationKey="sheet" navigationPresentation="modal" data-site="13" aria-labelledby data-exact-policy style="isolation:isolate;"><header data-exact-f="0" data-site="14" data-exact-bar><h2 class="c10" aria-level="2" data-exact-f="2048" data-exact-text data-fontshorthand="true" id="sheet-heading" role="heading" data-site="15">Sheet Title</h2></header><button class="c3" data-button-style="bordered" data-exact-f="28672" data-native data-testid="empty-label" type="button" data-site="16" aria-label><span class="c4" data-exact-f="2048" data-exact-text data-site="17">Action</span></button></div><!----></div></div></div>\n`;
const MAIN_ADOPTED_ROOT = `<div class="c1" data-exact-f="4229" navigationback="nav" navigationkey="sheet" data-site="0" data-exact-policy="" data-exact-paint="[4261,null]" style="isolation:isolate;" data-exact-tab-bar-placed="" data-exact-sidebar=""><div class="c2" data-exact-f="4096" data-testid="tablist" role="tablist" data-site="1" aria-orientation="" inert="" data-exact-sidebar-tabs=""><button class="c3" data-button-style="bordered" data-exact-f="28672" data-native="" data-testid="empty-tab" role="tab" type="button" data-site="2" aria-controls=""><span class="c4" data-exact-f="2048" data-exact-text="" data-site="3">First</span></button><button class="c3" aria-controls="panel-b" aria-selected="true" data-button-style="bordered" data-exact-f="28672" data-native="" data-testid="second-tab" role="tab" type="button" data-site="4"><span class="c4" data-exact-f="2048" data-exact-text="" data-site="5">Second</span></button></div><div class="c5" data-exact-f="4096" data-testid="empty-panel" role="tabpanel" data-site="6" id="" data-exact-paint="[4128,null]" inert="" style="visibility:hidden;"><!----><div class="c6" data-exact-f="4097" navigationkey="first" data-site="7" data-exact-unbuilt=""></div><!----></div><div class="c5" data-exact-f="4096" data-testid="second-panel" id="panel-b" role="tabpanel" data-site="9" data-exact-paint="[4128,null]" style="isolation:isolate;" data-exact-scrim="on"><!----><div class="c1" data-exact-f="4097" navigationkey="base" data-site="10" inert="" data-exact-covered=""><header data-exact-f="0" data-site="11" data-exact-bar=""><h1 class="c8" aria-level="1" data-exact-f="2048" data-exact-text="" data-fontshorthand="true" role="heading" data-site="12">Base</h1></header></div><div class="c9" data-exact-f="4101" data-testid="sheet" navigationkey="sheet" navigationpresentation="modal" data-site="13" aria-labelledby="" data-exact-policy="" style="isolation:isolate;" data-exact-dialog="" role="dialog" aria-modal="true"><header data-exact-f="0" data-site="14" data-exact-bar=""><h2 class="c10" aria-level="2" data-exact-f="2048" data-exact-text="" data-fontshorthand="true" id="sheet-heading" role="heading" data-site="15">Sheet Title</h2></header><button class="c3" data-button-style="bordered" data-exact-f="28672" data-native="" data-testid="empty-label" type="button" data-site="16" aria-label=""><span class="c4" data-exact-f="2048" data-exact-text="" data-site="17">Action</span></button></div><!----></div></div>`;
const MAIN_SHELL_WRITES = new Set([
  'div:data-exact-tab-bar-placed', 'div:data-exact-sidebar', 'tablist:data-exact-sidebar-tabs',
  'second-panel:data-exact-scrim', 'tablist:inert', 'div:data-exact-covered',
  'sheet:data-exact-dialog', 'sheet:role', 'sheet:aria-modal',
]);

chromeTest('host-read ARIA attributes bound to "" serve and adopt byte-identically to main with zero prop writes', async () => {
  await renderedPages(EXCLUSION_SOURCE, async (_, html, dist) => {
    const pageHtml = html('');
    const rootHtml = pageHtml.slice(pageHtml.indexOf('<div id="exact-root">'), pageHtml.indexOf('<script type="application/vnd.exact.checkpoint"'));
    expect(rootHtml).toBe(MAIN_SERVED_ROOT);

    const server = Bun.serve({ hostname: '127.0.0.1', port: 0, fetch(req) {
      return new Response(Bun.file(resolve(dist, new URL(req.url).pathname.slice(1) || 'index.html')));
    } });
    const browser = await suiteBrowser();
    try {
      const page = await browser.newPage({ viewport: { width: 1280, height: 720 } });
      await page.addInitScript(watchAttributes);
      await page.goto(server.url.href);
      await page.waitForFunction(() => globalThis.exact?.ready === true, null, { timeout: 10000 });
      await page.waitForFunction(
        () => document.querySelector('[data-testid="sheet"]')?.getAttribute('aria-modal') === 'true',
        null,
        { timeout: 10000 },
      );
      const result = await page.evaluate(() => ({
        startedBefore: globalThis.__startedBefore,
        reused: ['tablist', 'empty-tab', 'empty-panel', 'sheet', 'empty-label'].every(
          id => globalThis.__served?.[id] && document.querySelector(`[data-testid="${id}"]`) === globalThis.__served[id],
        ),
        writes: globalThis.__drainWrites(),
        adoptedRootHtml: document.getElementById('exact-root').innerHTML,
      }));
      expect(result.startedBefore).toBe(false);
      expect(result.reused).toBe(true);
      expect(result.adoptedRootHtml).toBe(MAIN_ADOPTED_ROOT);
      const nonShellWrites = Object.fromEntries(Object.entries(result.writes).filter(([k]) => !MAIN_SHELL_WRITES.has(k)));
      expect(nonShellWrites).toEqual({});
      await page.close();
    } finally { await browser.close(); server.stop(true); }
  }, {}, {}, 'js');
}, 180_000);

const PERSISTED_BRANCH_SOURCE = `routes nav
  home "/" render=build activate=idle

component Repro
  state empty = false persist
  action toggle
    empty = !empty
  view
    column
      if empty
        input value="" aria-label="Field" spellcheck="" aria-activedescendant="" testId="fld"
      else
        input value="" aria-label="Field" spellcheck="true" aria-activedescendant="apple" testId="fld"
      if empty
        text "Plain" testId="drop"
      else
        text "WithEmpty" aria-current="" testId="drop"
      button "Toggle" press=toggle testId="toggle"
`;

chromeTest('persisted-branch adoption clears stale literal-omitted attributes on a reused element', async () => {
  await renderedPages(PERSISTED_BRANCH_SOURCE, async (_, html, dist) => {
    const servedTag = html('').match(/<input[^>]*data-testid="fld"[^>]*>/)?.[0] ?? '';
    expect(servedTag).toContain('spellcheck="true"');
    expect(servedTag).toContain('aria-activedescendant="apple"');

    const server = Bun.serve({ hostname: '127.0.0.1', port: 0, fetch(req) {
      return new Response(Bun.file(resolve(dist, new URL(req.url).pathname.slice(1) || 'index.html')));
    } });
    const browser = await suiteBrowser();
    try {
      const page = await browser.newPage();
      await page.addInitScript(watchAttributes);
      await page.goto(server.url.href);
      await page.waitForFunction(() => globalThis.exact?.ready === true, null, { timeout: 10000 });
      const read = () => page.evaluate(async () => {
        const el = document.querySelector('[data-testid="fld"]');
        const drop = document.querySelector('[data-testid="drop"]');
        const readAgent = (globalThis.__readAgent ??= await globalThis.exact.attachReads());
        const nodes = (await readAgent({ op: 'tree' })).nodes;
        const props = nodes.find(n => n.props?.testId === 'fld')?.props ?? {};
        const dropProps = nodes.find(n => n.props?.testId === 'drop')?.props ?? {};
        return {
          reused: globalThis.__served?.fld != null && el === globalThis.__served.fld,
          reusedDrop: globalThis.__served?.drop != null && drop === globalThis.__served.drop,
          dom: { spellcheck: el.getAttribute('spellcheck'), active: el.getAttribute('aria-activedescendant') },
          activeProp: props.accessibilityActiveDescendant,
          dropCurrent: dropProps.accessibilityCurrent,
        };
      });
      expect(await read()).toEqual({
        reused: true,
        reusedDrop: true,
        dom: { spellcheck: 'true', active: 'apple' },
        activeProp: 'apple',
        dropCurrent: undefined,
      });
      expect(await page.evaluate(() => globalThis.__drainWrites())).toEqual({});

      await page.locator('[data-testid="toggle"]').click();
      await page.waitForFunction(() => !document.querySelector('[data-testid="fld"]')?.hasAttribute('spellcheck'));
      const afterToggle = await read();
      expect(afterToggle.dom).toEqual({ spellcheck: null, active: null });
      expect(afterToggle.activeProp).toBeUndefined();
      expect(afterToggle.dropCurrent).toBeUndefined();

      await page.reload();
      await page.waitForFunction(() => globalThis.exact?.ready === true, null, { timeout: 10000 });
      expect(await read()).toEqual({
        reused: true,
        reusedDrop: true,
        dom: { spellcheck: null, active: null },
        activeProp: undefined,
        dropCurrent: undefined,
      });
      await page.close();
    } finally { await browser.close(); server.stop(true); }
  }, {}, {}, 'js');
}, 180_000);

const LAZY_ROWS_SOURCE = `routes nav
  home "/" render=build activate=idle

component Repro
  state items = ["first", "second", "third"]
  state cur = ""
  state hint = ""
  action fill
    cur = "page"
    hint = "false"
  view
    column
      text "**Bold** *italic*" markup="markdown" aria-description="" testId="md-text"
      text markup="markdown" aria-description="" testId="md-runs"
        text "One" aria-keyshortcuts="" testId="md-run-1"
        text "Two" testId="md-run-2"
      list
        text "Lead" aria-keyshortcuts="" testId="list-lead"
        for item in items key=item
          column aria-current=cur testId=("li-" + item)
            input value="" aria-label=item spellcheck=hint testId=("li-" + item + "-input")
      column
        for item in items key=item
          column aria-current=cur aria-activedescendant="" testId=item
            text markup="markdown"
              text "Run A"
              text "Run B"
            text item
            input value="" aria-label=item spellcheck=hint autocapitalize="" testId=(item + "-input")
      button "Fill" press=fill testId="fill"
`;

chromeTest('held-adoption keyed rows omit empty attributes with no checkpoint side-record and zero adoption writes', async () => {
  await renderedPages(LAZY_ROWS_SOURCE, async (_, html, dist) => {
    const pageHtml = html('');
    const rootHtml = pageHtml.slice(pageHtml.indexOf('<div id="exact-root">'), pageHtml.indexOf('<script type="application/vnd.exact.checkpoint"'));
    for (const attr of ['aria-current', 'aria-activedescendant', 'aria-description', 'aria-keyshortcuts', 'spellcheck', 'autocapitalize']) {
      expect(rootHtml).not.toContain(attr);
    }
    const checkpointJson = JSON.parse(/<script type="application\/vnd\.exact\.checkpoint"[^>]*>([\s\S]*?)<\/script>/.exec(pageHtml)?.[1] ?? '{}');
    expect(checkpointJson.omitted).toBeUndefined();

    const server = Bun.serve({ hostname: '127.0.0.1', port: 0, fetch(req) {
      return new Response(Bun.file(resolve(dist, new URL(req.url).pathname.slice(1) || 'index.html')));
    } });
    const browser = await suiteBrowser();
    try {
      const page = await browser.newPage();
      await page.addInitScript(watchAttributes);
      await page.addInitScript(() => {
        const pending = (globalThis.__pendingAdoptionTasks = []);
        const origNow = performance.now.bind(performance);
        const origPostTask = globalThis.scheduler?.postTask?.bind(globalThis.scheduler);
        let step = 0;
        globalThis.__restoreAdoptionClock = () => { performance.now = origNow; };
        performance.now = () => {
          const root = document.getElementById('exact-root');
          if (root?.firstElementChild?.$exactTree) return origNow() + (step += 25);
          return origNow();
        };
        Object.defineProperty(globalThis, 'scheduler', {
          value: {
            postTask(fn, opts) {
              if (document.getElementById('exact-root')?.firstElementChild?.$exactTree) {
                return new Promise(resolve => pending.push(() => resolve(fn())));
              }
              return origPostTask ? origPostTask(fn, opts) : Promise.resolve().then(fn);
            },
          },
          configurable: true,
        });
        // Verify startup (`read` + `mount`) never scans waiting rows' descendants.
        globalThis.__waitingChildReads = 0;
        document.addEventListener('readystatechange', () => {
          if (document.readyState !== 'interactive') return;
          for (const id of ['second', 'third', 'li-second', 'li-third']) {
            const el = document.querySelector(`[data-testid="${id}"]`);
            if (!el) continue;
            for (const prop of ['children', 'childNodes', 'firstElementChild']) {
              const desc = Object.getOwnPropertyDescriptor(Element.prototype, prop)
                ?? Object.getOwnPropertyDescriptor(Node.prototype, prop);
              Object.defineProperty(el, prop, {
                configurable: true,
                get() {
                  if (!globalThis.exact?.ready) globalThis.__waitingChildReads++;
                  return desc.get.call(this);
                },
              });
            }
          }
        });
      });
      await page.goto(server.url.href);
      await page.waitForFunction(() => globalThis.exact?.ready === true, null, { timeout: 10000 });
      expect(await page.evaluate(() => globalThis.__waitingChildReads)).toBe(0);

      const readState = () => page.evaluate(async () => {
        const readAgent = (globalThis.__readAgent ??= await globalThis.exact.attachReads());
        const nodes = (await readAgent({ op: 'tree' })).nodes;
        const byId = Object.fromEntries(nodes.filter(n => n.props?.testId).map(n => [n.props.testId, n.props]));
        const secondNode = nodes.find(n => n.props?.testId === 'second');
        const secondDetail = secondNode ? (await readAgent({ op: 'layout', id: secondNode.id })).node?.props ?? {} : {};
        const el = id => document.querySelector(`[data-testid="${id}"]`);
        return {
          pending: globalThis.__pendingAdoptionTasks.length,
          adopted: ['first', 'second', 'third', 'li-second'].map(id => el(id)?.$exactTree === true),
          domRows: ['first', 'second', 'third'].map(id => [el(id)?.getAttribute('aria-current'), el(id)?.getAttribute('aria-activedescendant')]),
          agentRows: ['first', 'second', 'third'].map(id => [byId[id]?.accessibilityCurrent, byId[id]?.accessibilityActiveDescendant]),
          liSecondCurrent: byId['li-second']?.accessibilityCurrent,
          secondLayout: [secondDetail.accessibilityCurrent, secondDetail.accessibilityActiveDescendant],
          domInputs: ['first', 'second', 'third'].map(id => [el(id + '-input')?.getAttribute('spellcheck'), el(id + '-input')?.getAttribute('autocapitalize')]),
          mdDesc: byId['md-text']?.accessibilityHint,
          mdRunsDesc: byId['md-runs']?.accessibilityHint,
          leadShortcut: byId['list-lead']?.accessibilityKeyShortcuts,
        };
      });

      // Before releasing the pending adoption task: row 0 adopted, rows 1 and 2 await adoption,
      // and passive `tree`/`layout` report what the DOM carries consistently across all rows.
      expect(await readState()).toEqual({
        pending: 1,
        adopted: [true, false, false, false],
        domRows: [[null, null], [null, null], [null, null]],
        agentRows: [[undefined, undefined], [undefined, undefined], [undefined, undefined]],
        liSecondCurrent: undefined,
        secondLayout: [undefined, undefined],
        domInputs: [[null, null], [null, null], [null, null]],
        mdDesc: undefined,
        mdRunsDesc: undefined,
        leadShortcut: undefined,
      });

      // Release the pending adoption task and verify zero DOM attribute writes and identical tree props.
      await page.evaluate(() => {
        globalThis.__restoreAdoptionClock();
        const tasks = globalThis.__pendingAdoptionTasks;
        for (let i = 0; tasks.length && i < 16; i++) tasks.shift()();
      });
      await page.waitForFunction(() => globalThis.exact.inflight.n === 0, null, { timeout: 10000 });
      expect(await readState()).toEqual({
        pending: 0,
        adopted: [true, true, true, true],
        domRows: [[null, null], [null, null], [null, null]],
        agentRows: [[undefined, undefined], [undefined, undefined], [undefined, undefined]],
        liSecondCurrent: undefined,
        secondLayout: [undefined, undefined],
        domInputs: [[null, null], [null, null], [null, null]],
        mdDesc: undefined,
        mdRunsDesc: undefined,
        leadShortcut: undefined,
      });
      expect(await page.evaluate(() => globalThis.__drainWrites())).toEqual({});

      // Updating bound values propagates to every adopted row while keeping literal "" omitted.
      await page.locator('[data-testid="fill"]').click();
      await page.waitForFunction(() => document.querySelector('[data-testid="third"]')?.getAttribute('aria-current') === 'page');
      expect(await readState()).toEqual({
        pending: 0,
        adopted: [true, true, true, true],
        domRows: [['page', null], ['page', null], ['page', null]],
        agentRows: [['page', undefined], ['page', undefined], ['page', undefined]],
        liSecondCurrent: 'page',
        secondLayout: ['page', undefined],
        domInputs: [['false', null], ['false', null], ['false', null]],
        mdDesc: undefined,
        mdRunsDesc: undefined,
        leadShortcut: undefined,
      });
      await page.close();
    } finally { await browser.close(); server.stop(true); }
  }, {}, {}, 'js');
}, 180_000);

const PRODUCTION_SOURCE = `routes nav
  home "/" render=build activate=idle

component Repro
  state on = false
  state empty = false persist
  action fill
    on = true
  action clear
    on = false
  action toggleBranch
    empty = !empty
  view
    column autocorrect="off" spellcheck="false"
      input value="" aria-label="Lit" spellcheck="" aria-activedescendant="" testId="lit"
      input value="" aria-label="Dyn" spellcheck=(on ? "false" : "") aria-current=(on ? "page" : "") testId="dyn"
      if empty
        input value="" aria-label="Branch" spellcheck="" testId="branch"
      else
        input value="" aria-label="Branch" spellcheck="true" testId="branch"
      textarea value="hello" markup="markdown" spellcheck=(on ? "false" : "") testId="md"
      button "Fill" press=fill testId="fill"
      button "Clear" press=clear testId="clear"
      button "Branch" press=toggleBranch testId="toggle-branch"
`;

chromeTest('production builds ship no omitted-attribute record while keeping empty-attribute removal', async () => {
  const root = resolve(import.meta.dir, '../..');
  const tmp = mkdtempSync(resolve(root, 'target/prod-omitted-'));
  const browser = await suiteBrowser();
  try {
    writeFileSync(resolve(tmp, 'app.json'), JSON.stringify({ name: 'Prod Omitted', app: { id: 'test.prod.omitted', name: 'Prod Omitted' }, host: { web: {} } }));
    writeFileSync(resolve(tmp, 'app.contract'), PRODUCTION_SOURCE);
    for (const renderMode of ['none', 'js']) {
      const dist = resolve(tmp, `dist-${renderMode}`);
      mkdirSync(dist, { recursive: true });
      const built = spawnSync(
        process.execPath,
        ['host/web-js/build.mjs', 'prod-omitted', '--out', dist, '--render', renderMode, '--production'],
        { cwd: root, env: { ...process.env, EXACT_APP_DIR: tmp }, encoding: 'utf8' },
      );
      expect({ renderMode, status: built.status, err: built.status ? built.stdout + built.stderr : '' }).toEqual({ renderMode, status: 0, err: '' });
      for (const file of readdirSync(dist).filter(f => f.endsWith('.js'))) {
        const code = readFileSync(resolve(dist, file), 'utf8');
        for (const symbol of ['$omitted', '$omittedTree', '$servedOmitted', 'waitingOmitted']) {
          expect(code, `${renderMode} ${file} must not ship ${symbol}`).not.toContain(symbol);
        }
      }
      if (renderMode === 'js') {
        const pageHtml = readFileSync(resolve(dist, 'index.html'), 'utf8');
        const cp = /<script type="application\/vnd\.exact\.checkpoint"[^>]*>([\s\S]*?)<\/script>/.exec(pageHtml)?.[1] ?? '';
        expect(cp).not.toContain('"omitted"');
      }
      const server = Bun.serve({ hostname: '127.0.0.1', port: 0, fetch(req) {
        return new Response(Bun.file(resolve(dist, new URL(req.url).pathname.slice(1) || 'index.html')));
      } });
      try {
        const page = await browser.newPage();
        await page.goto(server.url.href);
        await page.waitForFunction(() => globalThis.exact?.ready === true && !!document.querySelector('[data-testid="md"]')?.exactMarkup, null, { timeout: 10000 });
        const snap = () => page.evaluate(() => {
          const el = id => document.querySelector(`[data-testid="${id}"]`);
          return {
            lit: [el('lit').getAttribute('spellcheck'), el('lit').getAttribute('aria-activedescendant'), el('lit').$omitted],
            dyn: [el('dyn').getAttribute('spellcheck'), el('dyn').getAttribute('aria-current'), el('dyn').$omitted],
            branch: [el('branch').getAttribute('spellcheck'), el('branch').$omitted],
            md: [el('md').getAttribute('spellcheck'), el('md').spellcheck, el('md').$omitted],
          };
        });
        expect(await snap()).toEqual({
          lit: [null, null, undefined],
          dyn: [null, null, undefined],
          branch: ['true', undefined],
          md: [null, false, undefined],
        });
        await page.locator('[data-testid="fill"]').click();
        await page.waitForFunction(() => document.querySelector('[data-testid="dyn"]')?.getAttribute('spellcheck') === 'false');
        expect(await snap()).toEqual({
          lit: [null, null, undefined],
          dyn: ['false', 'page', undefined],
          branch: ['true', undefined],
          md: ['false', false, undefined],
        });
        await page.locator('[data-testid="clear"]').click();
        await page.waitForFunction(() => !document.querySelector('[data-testid="dyn"]')?.hasAttribute('spellcheck'));
        expect(await snap()).toEqual({
          lit: [null, null, undefined],
          dyn: [null, null, undefined],
          branch: ['true', undefined],
          md: [null, false, undefined],
        });
        if (renderMode === 'js') {
          await page.locator('[data-testid="toggle-branch"]').click();
          await page.waitForFunction(() => !document.querySelector('[data-testid="branch"]')?.hasAttribute('spellcheck'));
          await page.reload();
          await page.waitForFunction(() => globalThis.exact?.ready === true && !!document.querySelector('[data-testid="md"]')?.exactMarkup, null, { timeout: 10000 });
          expect(await page.evaluate(() => {
            const b = document.querySelector('[data-testid="branch"]');
            return [b.getAttribute('spellcheck'), b.$omitted];
          })).toEqual([null, undefined]);
        }
        await page.close();
      } finally { server.stop(true); }
    }
  } finally {
    await browser.close();
    rmSync(tmp, { recursive: true, force: true });
  }
}, 180_000);
