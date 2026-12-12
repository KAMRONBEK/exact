// Duo Lab's safe-area screens on the iPhone Duo, open and closed (LLP 1123 §"Duo Lab", §"Tests"): each screen's
// authored tests (`apps/duo-lab/safe-areas/*.test.contract` and `apps/duo-lab/safe-area-screens.test.contract`), which
// read the expectations the screen states; the native frame and content inset of scrollers that reach under the bars or
// the strip (`nav-large` C8, `strip` C13, `carousel` C33); and the iOS 27.1 vertical-split arrangement pane checks
// (`panes` C24c: allocation 234 -> 284 -> 234 over the 34-point bottom band on the closed Duo).
import { readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { runTests } from '../agent-test.mjs';

/** The leg. `open`, `pose`, `settle`, `check` and `record` are the Duo smoke's; `hinge(deg)` sets the device's hinge
 * outside a session, and `scrollFrame(s, id)` reads a scroller's frame. */
export async function safeAreasDuo({ root, open, pose, settle, check, record, hinge, scrollFrame }) {
  const dir = resolve(root, 'apps/duo-lab/safe-areas');
  const files = [
    ...readdirSync(dir).filter((f) => f.endsWith('.test.contract')).sort().map((f) => [f, resolve(dir, f)]),
    ['safe-area-screens.test.contract', resolve(root, 'apps/duo-lab/safe-area-screens.test.contract')],
  ];
  for (const [panel, deg] of [['open', 180], ['closed', 0]]) {
    hinge(deg);
    for (const [label, file] of files) {
      // `UISplitArrangement().axes(.vertical)` hides `.secondary` on the open Duo's wide inner panel (C24c runs on the closed panel).
      if (panel === 'open' && label === 'panes.test.contract') continue;
      try {
        const r = await runTests({ host: 'ios', app: 'duo-lab', chrome: 'platform', file });
        record(r.passed === r.results.length, `safe-areas ${label}, ${panel}: ${r.results.flatMap((t) => t.failures).join(', ')}`);
      } catch (e) { record(false, `safe-areas ${label}, ${panel}: ${e.message}`); }
    }
    for (const [screen, scroller, edges] of [['nav-large', 'nav-large-scroll', ['top']], ['strip', 'strip-scroll', ['left', 'right']], ['carousel', 'carousel-rail', ['left', 'right']]]) {
      const tag = `safe-areas ${screen}, ${panel}`;
      const s = await open({ host: 'ios', app: 'duo-lab', url: `/safe-areas/${screen}` });
      try {
        await pose(s, deg);
        await settle(s);
        const l = await s.layout();
        const route = l.nodes.find((n) => n.testId === `${screen}-root`);
        const box = l.nodes.find((n) => n.testId === scroller);
        const frame = await scrollFrame(s, scroller);
        if (!check(route && box && frame && box.port, `${tag}: the route, its scroller and the scroller's frame and port are laid out`)) continue;
        const [px, py, pw, ph] = box.port;
        const inset = { top: py - frame.y, left: px - frame.x, right: frame.x + frame.w - (px + pw), bottom: frame.y + frame.h - (py + ph) };
        const band = { top: route.y, left: route.x, right: l.viewport.w - (route.x + route.w), bottom: l.viewport.h - (route.y + route.h) };
        console.log(`  ${tag}: route ${JSON.stringify([route.x, route.y, route.w, route.h])}, scroller box ${JSON.stringify([box.x, box.y, box.w, box.h])}, frame ${JSON.stringify(frame)}, insets ${JSON.stringify(inset)}`);
        for (const edge of edges) {
          const reaches = edge === 'top' ? frame.y : edge === 'left' ? frame.x : edge === 'right' ? l.viewport.w - (frame.x + frame.w) : l.viewport.h - (frame.y + frame.h);
          check(Math.abs(reaches) < 0.5, `${tag}: the scroller reaches the ${edge} edge under the band (${reaches} short)`);
          check(Math.abs(inset[edge] - band[edge]) < 0.5, `${tag}: its ${edge} content inset is the band, ${band[edge]} (${inset[edge]})`);
        }
      } catch (e) { check(false, `${tag}: ${e.message}`); } finally { await s.close(); }
    }
    if (panel === 'closed') {
      const panesTag = `safe-areas panes arrangement, ${panel}`;
      const sp = await open({ host: 'ios', app: 'duo-lab', url: '/safe-areas/panes' });
      try {
        await pose(sp, deg);
        await settle(sp);
        const verdict = async (id) => (await sp.tree()).nodes.find((n) => n.props?.testId === id)?.props?.text;
        for (const [step, tapId] of [['initial 200', null], ['grown 250', 'panes-250'], ['shrunk 200', 'panes-200']]) {
          if (tapId) { await sp.tap(tapId); await settle(sp); }
          check(await verdict('panes-allocation-height-verdict') === 'holds', `${panesTag} (${step}): allocation holds (${await verdict('panes-allocation-height-read')})`);
          check(await verdict('panes-top-clear-bottom-verdict') === 'holds', `${panesTag} (${step}): top pane clear of bottom band (${await verdict('panes-top-clear-bottom-read')})`);
          check(await verdict('panes-bottom-root-top-verdict') === 'holds' && await verdict('panes-bottom-root-bottom-verdict') === 'holds', `${panesTag} (${step}): bottom pane content root holds`);
          check(await verdict('panes-settled-verdict') === 'holds', `${panesTag} (${step}): settled (${await verdict('panes-settled-read')})`);
        }
      } catch (e) { check(false, `${panesTag}: ${e.message}`); } finally { await sp.close(); }
    }
  }
}
