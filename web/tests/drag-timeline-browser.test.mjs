import {expect, setDefaultTimeout, test} from 'bun:test';
import {copyFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {publishedPage} from './support/browser.mjs';

setDefaultTimeout(60_000);
const app = `keyframes fade:
  from opacity=0
  to opacity=1
keyframes dim:
  from opacity=0.5
  to opacity=0.5
style Mark:
  animation="fade 1s linear both"
  animation-timeline="--grade"
  width=20
  height=20
component App:
  state result = "none"
  state shown = true
  state open = 0
  state short = false
  action shorten:
    short = true
  action good:
    result = "Good"
  action toggle:
    shown = !shown
  action settle(target: number, velocity: number):
    open = target
  view:
    column width=400:
      button "Toggle" testId="toggle" press=toggle
      text result testId="result"
      column timeline-scope="--grade":
        if shown:
          box testId="card" translate=(result == "Good" ? "16px 0px" : "0px 0px") width=400 height=100 gesture="swipe(both, knee=25%, follow=both)" swiperight=good -exact-drag-timeline="--grade x":
            box testId="right" class=Mark animation-range="0px 64px":
              box testId="own" width=10 height=10 animation="dim 1s linear both"
            box testId="late" class=Mark animation="fade 1s linear 1s both" animation-range="0px 64px"
            box testId="full" class=Mark animation-range="knee 0% knee 100%"
            box testId="fifth" class=Mark animation-range="knee 0% knee 20%"
            box testId="step" class=Mark animation-range="10px 10px"
        box testId="left" class=Mark opacity=0.75 animation-range="knee 0% knee -100%"
      box testId="apart" class=Mark opacity=0.75 animation-range="0px 64px"
      button "Shorten" testId="shorten" press=shorten
      box testId="row" width=400 height=60 gesture=(short ? "swipe(both, knee=40, commit=110)" : "swipe(both, knee=64, commit=110)") -exact-drag-timeline="--row x":
        box testId="amount" class=Mark animation-timeline="--row" animation-range="knee 0% knee 400%"
      box testId="sheet" width=300 height=100 translate=\`0px \${open}px\` gesture="detents(translate, 0, 100)" detentrelease=settle -exact-drag-timeline="--sheet":
        box testId="behind" width=20 height=20 animation="fade 1s linear both" animation-timeline="--sheet" animation-range="0px 100px"
`;

for (const engine of ['chromium', 'firefox', 'webkit']) for (const mode of ['release', 'development']) {
  test(`${engine}/${mode}: an animation follows the drag of its card`, async () => {
    const folder = mkdtempSync(join(tmpdir(), 'exact-drag-timeline-'));
    let browser;
    try {
      const source = join(folder, 'app');
      mkdirSync(source);
      copyFileSync(new URL('../../apps/hello/app.json', import.meta.url), join(source, 'app.json'));
      writeFileSync(join(source, 'app.contract'), app);
      browser = await suiteBrowser(engine);
      const page = await publishedPage(source, join(folder, 'site'), browser, {flags: mode === 'development' ? ['--dev'] : []});
      const errors = [];
      page.on('pageerror', error => errors.push(error.message));
      const look = id => page.getByTestId(id).evaluate(el => Number(getComputedStyle(el).opacity));
      const ready = id => page.waitForFunction(id => document.querySelector(`[data-testid=${id}]`)?.$gestureDetach, id);
      // Reads the element's place and a follower's look after every callback of the same frame.
      const inOneFrame = (id, follower) => page.evaluate(([id, follower]) => new Promise(done => {
        const [box, mark] = [id, follower].map(id => document.querySelector(`[data-testid=${id}]`));
        requestAnimationFrame(() => requestAnimationFrame(() => {
          const [x, y = '0'] = getComputedStyle(box).translate.split(' ');
          done({x: parseFloat(x) || 0, y: parseFloat(y), opacity: Number(getComputedStyle(mark).opacity)});
        }));
      }), [id, follower]);
      const releaseFrames = async (source, follower) => {
        await page.evaluate(([source, follower]) => { window.seenFrames = new Promise(done => {
          const [box, mark] = [source, follower].map(id => document.querySelector(`[data-testid=${id}]`));
          const seen = [];
          // Each frame is one step of the clock, so a slow machine sees the whole spring.
          let clock = document.timeline.currentTime;
          Object.defineProperty(document.timeline, 'currentTime', {configurable: true, get: () => clock});
          const sample = () => {
            clock += 16;
            const [x, y = '0'] = getComputedStyle(box).translate.split(' ');
            seen.push([parseFloat(x) || 0, parseFloat(y), Number(getComputedStyle(mark).opacity)]);
            if (box.getAnimations().length || seen.length < 3) requestAnimationFrame(sample);
            else {
              delete document.timeline.currentTime;
              done(seen);
            }
          };
          addEventListener('pointerup', () => queueMicrotask(() => requestAnimationFrame(sample)), {once: true});
        }); }, [source, follower]);
        await page.mouse.up();
        return page.evaluate(() => window.seenFrames);
      };
      const near = (value, wanted) => expect(Math.abs(value - wanted), `${value} is not ${wanted}`).toBeLessThan(0.02);
      const portion = value => Math.min(Math.max(value, 0), 1);
      expect(await look('right')).toBe(0);
      expect(await look('left')).toBe(0);
      await ready('card');
      await ready('sheet');
      // No drag reaches this one, so its own look shows.
      expect(await look('apart')).toBe(0.75);

      const card = await page.getByTestId('card').boundingBox();
      const [x, y] = [card.x + 100, card.y + 80];
      for (const reducedMotion of ['reduce', 'no-preference']) {
        await page.emulateMedia({reducedMotion});
        await page.mouse.move(x, y);
        await page.mouse.down();
        await page.mouse.move(x + 20, y);
        for (const finger of [44, 90, 30, -50]) {
          await page.mouse.move(x + finger, y + 120);
          const at = await inOneFrame('card', 'right');
          near(at.y, 120);
          expect(Math.abs(at.x)).toBeGreaterThan(5);
          near(at.opacity, portion(at.x / 64));
          near(await look('left'), portion(-at.x / 100));
          near(await look('full'), portion(at.x / 100));
          near(await look('fifth'), portion(at.x / 20));
          near(await look('late'), portion(at.x / 32 - 1));
          expect(await look('step')).toBe(at.x < 10 ? 0 : 1);
          expect(await look('own')).toBe(0.5);
        }
        // The card is left of its place and below it, and both coordinates return in the same frames.
        const back = await releaseFrames('card', 'left');
        expect(back.some(([x, y]) => x < 0 && y > 0 && y < 120)).toBe(reducedMotion === 'no-preference');
        for (const [x, , opacity] of back) near(opacity, portion(-x / 100));
        expect(back.at(-1)).toEqual([0, 0, 0]);
        expect(await page.getByTestId('result').textContent()).toBe('none');
      }

      await page.mouse.move(x, y);
      await page.mouse.down();
      await page.mouse.move(x + 20, y);
      for (const moved of [10, 50, 100, 80]) {
        await page.mouse.move(x + 20 + moved, y);
        const at = await inOneFrame('card', 'full');
        near(at.x, moved);
        near(at.opacity, moved / 100);
        near(await look('fifth'), portion(moved / 20));
      }
      await page.getByTestId('card').evaluate(el => el.style.width = '300px');
      near((await inOneFrame('card', 'full')).opacity, 0.8);
      const returning = await releaseFrames('card', 'full');
      expect(returning.some(([x]) => x > 0 && x < 80)).toBe(true);
      for (const [x, , opacity] of returning) near(opacity, portion(x / 100));
      expect(returning.at(-1)).toEqual([0, 0, 0]);
      expect(await page.getByTestId('result').textContent()).toBe('none');

      // A class can move the idle card without rewriting its inline translation.
      await page.addStyleTag({content: '.shift { translate: 16px !important }'});
      const shift = on => page.getByTestId('card').evaluate((el, on) => {
        el.classList.toggle('shift', on);
        el.style.opacity = on ? '0.9' : '1';
      }, on);
      await shift(true);
      const idle = await inOneFrame('card', 'full');
      near(idle.x, 16);
      near(idle.opacity, 0);
      await shift(false);

      await page.mouse.move(x, y);
      await page.mouse.down();
      await page.mouse.move(x + 20, y);
      await page.mouse.move(x + 95, y);
      near((await inOneFrame('card', 'full')).opacity, 1);
      await page.mouse.up();
      await page.waitForFunction(() => document.querySelector('[data-testid=result]').textContent === 'Good');

      const rest = await inOneFrame('card', 'full');
      near(rest.x, 16);
      near(rest.opacity, 0);

      // The release spring moves the sheet and what follows it in the same frames.
      const sheet = await page.getByTestId('sheet').boundingBox();
      await page.mouse.move(sheet.x + 100, sheet.y + 50);
      await page.mouse.down();
      await page.mouse.move(sheet.x + 100, sheet.y + 70);
      // Past halfway, so that the sheet opens however slowly the pointer moves.
      await page.mouse.move(sheet.x + 100, sheet.y + 140);
      const seen = await releaseFrames('sheet', 'behind');
      expect(seen.filter(([, y]) => y > 60 && y < 99).length).toBeGreaterThan(3);
      for (const [, y, opacity] of seen) near(opacity, portion(y / 100));
      expect(seen.at(-1)).toEqual([0, 100, 1]);

      // Retuning changes both the cue and the release decision. An open row keeps its offset.
      await page.emulateMedia({reducedMotion: 'reduce'});
      const row = await page.getByTestId('row').boundingBox();
      await page.mouse.move(row.x + 80, row.y + 30);
      await page.mouse.down();
      await page.mouse.move(row.x + 100, row.y + 30);
      await page.mouse.move(row.x + 148, row.y + 30);
      near(await look('amount'), 48 / 256);
      await page.getByTestId('shorten').evaluate(el => el.click());
      near((await inOneFrame('row', 'amount')).opacity, 48 / 160);
      await page.mouse.up();
      const open = await inOneFrame('row', 'amount');
      near(open.x, 110);
      near(open.opacity, 110 / 160);

      // Without a card nothing drives the mark outside it. A new card drives it again.
      await page.getByTestId('toggle').click();
      await page.waitForFunction(() => getComputedStyle(document.querySelector('[data-testid=left]')).opacity === '0.75');
      await page.getByTestId('toggle').click();
      await ready('card');
      expect(await look('left')).toBe(0);

      if (engine === 'chromium') {
        const card = page.getByTestId('card');
        await card.evaluate(el => {
          const parent = el.parentElement;
          parent.style.height = '100px';
          parent.style.overflowY = 'auto';
          parent.appendChild(document.createElement('div')).style.minHeight = '500px';
        });
        const {x, y} = await card.boundingBox();
        const cdp = await page.context().newCDPSession(page);
        const touch = (type, dy) => cdp.send('Input.dispatchTouchEvent', {
          type, touchPoints: dy == null ? [] : [{x: x + 100, y: y + dy}],
        });
        await touch('touchStart', 90);
        await touch('touchMove', 60);
        await touch('touchMove', 10);
        await touch('touchEnd');
        await page.waitForFunction(() => document.querySelector('[data-testid=card]').parentElement.scrollTop > 0);
        near((await inOneFrame('card', 'full')).y, 0);
      }
      expect(errors).toEqual([]);
    } finally {
      await browser?.close();
      rmSync(folder, {recursive: true, force: true});
    }
  });
}
