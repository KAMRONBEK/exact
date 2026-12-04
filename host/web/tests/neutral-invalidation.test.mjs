// Style invalidation and cascade invariants for `host/web/neutral.css` (#3088):
// Mounting or retiring a virtualized list row under the full shell and neutral stylesheet must not
// trigger Blink whole-subtree or sibling invalidation across unrelated list containers, while
// preserving exact matching and unlayered specificity-0 cascade priority for sheet-bar buttons,
// transparent route bars, and alert dialogs.
import { expect } from 'bun:test';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { suiteBrowser } from '../../../scripts/agent-launch.mjs';
import { engineTests } from '../../../scripts/coverage.mjs';
import { withLook } from '../look.mjs';

const web = resolve(import.meta.dir, '..');
const engineTest = await engineTests(['chromium']);
const sheet = withLook(readFileSync(resolve(web, 'index.html'), 'utf8')).match(/<style>([\s\S]*?)<\/style>/)[1];

async function traceEvents(cdp, fn, arg) {
  const events = [];
  let done;
  const ended = new Promise(r => { done = r; });
  const onData = ({ value }) => { if (value) events.push(...value); };
  const onComplete = () => done();
  cdp.on('Tracing.dataCollected', onData);
  cdp.on('Tracing.tracingComplete', onComplete);
  await cdp.send('Tracing.start', {
    traceConfig: { includedCategories: ['devtools.timeline', 'disabled-by-default-devtools.timeline.invalidationTracking'], recordMode: 'recordUntilFull' },
    transferMode: 'ReportEvents',
  });
  const result = await fn(arg);
  await cdp.send('Tracing.end');
  await ended;
  cdp.off('Tracing.dataCollected', onData);
  cdp.off('Tracing.tracingComplete', onComplete);
  return { events, result };
}

engineTest.chromium('mounting and retiring virtualized list rows avoids subtree invalidation while preserving neutral.css semantics and cascade priority', async () => {
  const browser = await suiteBrowser('chromium');
  const context = await browser.newContext({ viewport: { width: 1426, height: 906 }, colorScheme: 'light' });
  const page = await context.newPage();
  const cdp = await context.newCDPSession(page);
  try {
    await page.setContent(`<!doctype html><html><head><style>${sheet}</style>
      <style>
        :where(.msg-override) { margin-bottom: 4px; }
        :where(.after-override) { --exact-safe-area-inset-top: 8px; }
      </style>
    </head><body><div id="exact-root">
      <div id="bar-route" data-exact-bar-route style="--exact-safe-area-inset-top:10px;--exact-bar-height:52px">
        <div id="before-bar">before</div>
        <header id="clear-bar" data-exact-clear=""><h1>Title</h1></header>
        <div id="after-bar">after</div>
        <div id="after-bar-override" class="after-override">after override</div>
        <div id="bar-grid" role="list" style="height:400px;overflow:auto">
          <div data-exact-list-spacer aria-hidden="true" style="height:100px"></div>
          <div id="bar-trail" data-exact-list-spacer aria-hidden="true" style="height:1000px"></div>
        </div>
      </div>
      <div id="bar-exiting-route" data-exact-bar-route style="--exact-safe-area-inset-top:10px;--exact-bar-height:52px">
        <header data-exact-clear="" data-exiting=""><h1>Leaving</h1></header>
        <div id="after-exiting">after exiting</div>
      </div>
      <div id="bar-wrapped-route" data-exact-bar-route style="--exact-safe-area-inset-top:10px;--exact-bar-height:52px">
        <div data-exact-list-item><header data-exact-clear=""><h1>Wrapped</h1></header></div>
        <div id="after-wrapped">after wrapped</div>
      </div>
      <dialog id="alert" role="alertdialog" open>
        <div id="alert-msg" data-exact-text>Message</div>
        <button id="alert-ok" data-native data-button-style="bordered"><span data-exact-text>OK</span></button>
        <div id="alert-tail" data-exact-text>After button</div>
      </dialog>
      <dialog id="alert-authored" role="alertdialog" data-exact-authored-dialog open>
        <div id="alert-authored-msg" data-exact-text>Authored</div>
        <button data-native data-button-style="bordered"><span data-exact-text>OK</span></button>
      </dialog>
      <dialog id="alert-override" role="alertdialog" open>
        <div id="alert-msg-override" class="msg-override" data-exact-text>Message</div>
        <button data-native data-button-style="bordered"><span data-exact-text>OK</span></button>
      </dialog>
      <section navigationPresentation="modal">
        <header>
          <button id="sheet-lead-close" data-native data-button-style="bordered" aria-label="Cancel"><img id="sheet-lead-close-img" data-symbol-source="symbol:close" data-symbol-path="M0 0"></button>
          <h2>Sheet</h2>
          <button id="sheet-save" data-native data-button-style="bordered" aria-label="Save"><img id="sheet-save-img" data-symbol-source="symbol:checkmark" data-symbol-path="M0 0"></button>
          <button id="sheet-close" data-native data-button-style="bordered" aria-label="Close"><img id="sheet-close-img" data-symbol-source="symbol:close" data-symbol-path="M0 0"></button>
        </header>
        <div>Body</div>
      </section>
      <section navigationPresentation="popover">
        <div>
          <header>
            <div role="heading" aria-level="2">Pop</div>
            <button id="pop-close" data-native data-button-style="plain" aria-label="Close"><img id="pop-close-img" data-symbol-source="symbol:close" data-symbol-path="M0 0"></button>
          </header>
        </div>
      </section>
      <button id="plain-icon" data-native data-button-style="plain" aria-label="Star"><img id="plain-icon-img" data-symbol-source="symbol:star" data-symbol-path="M0 0"></button>
      <div id="grid" role="list" style="height:500px;overflow:auto">
        <div data-exact-list-spacer aria-hidden="true" style="height:100px"></div>
        <div id="trail" data-exact-list-spacer aria-hidden="true" style="height:1000px"></div>
      </div>
      <div id="listrows" role="list" data-listrows="true" style="height:300px;overflow:auto">
        <div data-exact-list-spacer aria-hidden="true" style="height:100px"></div>
        <div id="lr-trail" data-exact-list-spacer aria-hidden="true" style="height:1000px"></div>
      </div>
    </div></body></html>`);

    await page.evaluate(() => {
      const populate = (container, trail, withButtons) => {
        for (let i = 0; i < 40; i++) {
          const row = document.createElement('div');
          row.setAttribute('role', 'listitem');
          row.setAttribute('data-listitemkey', `n:${i}`);
          for (let c = 0; c < 5; c++) {
            const card = document.createElement('div');
            if (withButtons) {
              const btn = document.createElement('button');
              btn.setAttribute('data-button-style', 'plain');
              btn.setAttribute('aria-label', `Card ${c}`);
              btn.textContent = `Card ${c}`;
              card.append(btn);
            } else {
              const span = document.createElement('span');
              span.textContent = `Card ${c}`;
              card.append(span);
            }
            row.append(card);
          }
          container.insertBefore(row, trail);
        }
        void container.offsetHeight;
      };
      populate(document.getElementById('grid'), document.getElementById('trail'), true);
      populate(document.getElementById('bar-grid'), document.getElementById('bar-trail'), true);
      populate(document.getElementById('listrows'), document.getElementById('lr-trail'), false);
    });

    const semantics = await page.evaluate(() => ({
      beforeBar: getComputedStyle(document.getElementById('before-bar')).getPropertyValue('--exact-safe-area-inset-top').trim(),
      clearBar: getComputedStyle(document.getElementById('clear-bar')).getPropertyValue('--exact-safe-area-inset-top').trim(),
      afterBar: getComputedStyle(document.getElementById('after-bar')).getPropertyValue('--exact-safe-area-inset-top').trim(),
      afterBarOverride: getComputedStyle(document.getElementById('after-bar-override')).getPropertyValue('--exact-safe-area-inset-top').trim(),
      afterExiting: getComputedStyle(document.getElementById('after-exiting')).getPropertyValue('--exact-safe-area-inset-top').trim(),
      afterWrapped: getComputedStyle(document.getElementById('after-wrapped')).getPropertyValue('--exact-safe-area-inset-top').trim(),
      alertMsgMb: getComputedStyle(document.getElementById('alert-msg')).marginBottom,
      alertTailMb: getComputedStyle(document.getElementById('alert-tail')).marginBottom,
      alertAuthoredMb: getComputedStyle(document.getElementById('alert-authored-msg')).marginBottom,
      alertMsgOverrideMb: getComputedStyle(document.getElementById('alert-msg-override')).marginBottom,
      leadCloseImgDisplay: getComputedStyle(document.getElementById('sheet-lead-close-img')).display,
      leadCloseAfter: getComputedStyle(document.getElementById('sheet-lead-close'), '::after').content,
      saveImgDisplay: getComputedStyle(document.getElementById('sheet-save-img')).display,
      saveAfter: getComputedStyle(document.getElementById('sheet-save'), '::after').content,
      closeImgDisplay: getComputedStyle(document.getElementById('sheet-close-img')).display,
      closeImgPe: getComputedStyle(document.getElementById('sheet-close-img')).pointerEvents,
      closeOverflow: getComputedStyle(document.getElementById('sheet-close')).overflow,
      closeAfter: getComputedStyle(document.getElementById('sheet-close'), '::after').content,
      popCloseImgDisplay: getComputedStyle(document.getElementById('pop-close-img')).display,
      popCloseAfter: getComputedStyle(document.getElementById('pop-close'), '::after').content,
      plainIconOverflow: getComputedStyle(document.getElementById('plain-icon')).overflow,
      plainIconPe: getComputedStyle(document.getElementById('plain-icon-img')).pointerEvents,
    }));
    expect(semantics).toEqual({
      beforeBar: '10px',
      clearBar: '10px',
      afterBar: 'max(10px, 52px)',
      afterBarOverride: '8px',
      afterExiting: '10px',
      afterWrapped: 'max(10px, 52px)',
      alertMsgMb: '16px',
      alertTailMb: '0px',
      alertAuthoredMb: '0px',
      alertMsgOverrideMb: '4px',
      leadCloseImgDisplay: 'none',
      leadCloseAfter: '"Cancel"',
      saveImgDisplay: 'none',
      saveAfter: '"Save"',
      closeImgDisplay: 'block',
      closeImgPe: 'none',
      closeOverflow: 'visible',
      closeAfter: 'none',
      popCloseImgDisplay: 'block',
      popCloseAfter: 'none',
      plainIconOverflow: 'visible',
      plainIconPe: 'none',
    });

    const mountAndRetire = ({ id, trailId, withButtons }) => {
      const g = document.getElementById(id), trail = document.getElementById(trailId);
      const row = document.createElement('div');
      row.setAttribute('role', 'listitem');
      row.setAttribute('data-listitemkey', 'n:999');
      for (let c = 0; c < 5; c++) {
        const card = document.createElement('div');
        if (withButtons) {
          const btn = document.createElement('button');
          btn.setAttribute('data-button-style', 'plain');
          btn.setAttribute('aria-label', 'New');
          btn.textContent = 'New';
          card.append(btn);
        } else {
          const span = document.createElement('span');
          span.textContent = 'New';
          card.append(span);
        }
        row.append(card);
      }
      g.insertBefore(row, trail);
      void g.scrollTop;
      row.remove();
      void g.scrollTop;
    };

    const traceOp = async (arg) => {
      const { events } = await traceEvents(cdp, a => page.evaluate(mountAndRetire, a), arg);
      const lts = events.filter(e => e.name === 'UpdateLayoutTree' && e.ph === 'X');
      const sub = events.filter(e => e.name === 'StyleRecalcInvalidationTracking' && e.args?.data?.subtree === true).length;
      return { elems: lts.map(e => e.args?.elementCount ?? 0), sub };
    };

    // Standalone virtualized grid and a grid inside `[data-exact-bar-route]` restyle only the 11 new elements.
    const gridResult = await traceOp({ id: 'grid', trailId: 'trail', withButtons: true });
    expect(gridResult.sub).toBe(0);
    expect(Math.max(0, ...gridResult.elems)).toBeLessThanOrEqual(20);

    const barGridResult = await traceOp({ id: 'bar-grid', trailId: 'bar-trail', withButtons: true });
    expect(barGridResult.sub).toBe(0);
    expect(Math.max(0, ...barGridResult.elems)).toBeLessThanOrEqual(20);

    // Default-appearance `data-listrows` virtualized list: 0 subtree invalidations.
    const listrowsResult = await traceOp({ id: 'listrows', trailId: 'lr-trail', withButtons: false });
    expect(listrowsResult.sub).toBe(0);
    expect(Math.max(0, ...listrowsResult.elems)).toBeLessThan(100);

    // A later bare `*` rule (specificity 0,0,0) overrides both unlayered rules, while a later `@layer reset` loses.
    await page.setContent(`<!doctype html><html><head><style>${sheet}</style><style>* { margin-bottom: 0; --exact-safe-area-inset-top: 0px; }</style></head><body><div id="exact-root">
      <div data-exact-bar-route style="--exact-safe-area-inset-top:10px;--exact-bar-height:52px">
        <header data-exact-clear=""><h1>Title</h1></header>
        <div id="star-after">after</div>
      </div>
      <dialog role="alertdialog" open><div id="star-msg">Message</div><button>OK</button></dialog>
    </div></body></html>`);
    expect(await page.evaluate(() => ({
      msgMb: getComputedStyle(document.getElementById('star-msg')).marginBottom,
      afterTop: getComputedStyle(document.getElementById('star-after')).getPropertyValue('--exact-safe-area-inset-top').trim(),
    }))).toEqual({ msgMb: '0px', afterTop: '0px' });

    await page.setContent(`<!doctype html><html><head><style>${sheet}</style><style>@layer reset { * { margin: 0; --exact-safe-area-inset-top: 0px; } }</style></head><body><div id="exact-root">
      <div data-exact-bar-route style="--exact-safe-area-inset-top:10px;--exact-bar-height:52px">
        <header data-exact-clear=""><h1>Title</h1></header>
        <div id="layer-after">after</div>
      </div>
      <dialog role="alertdialog" open><div id="layer-msg">Message</div><button>OK</button></dialog>
    </div></body></html>`);
    expect(await page.evaluate(() => ({
      msgMb: getComputedStyle(document.getElementById('layer-msg')).marginBottom,
      afterTop: getComputedStyle(document.getElementById('layer-after')).getPropertyValue('--exact-safe-area-inset-top').trim(),
    }))).toEqual({ msgMb: '16px', afterTop: 'max(10px, 52px)' });
  } finally {
    await browser.close();
  }
}, 60_000);
