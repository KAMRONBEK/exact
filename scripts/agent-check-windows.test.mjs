import { describe, expect, test } from 'bun:test';
import { checkOp, judge } from './agent-check.mjs';
import { encodePng } from './png.mjs';

const solid = (w, h, rgba) => {
  const data = new Uint8Array(w * h * 4);
  for (let i = 0; i < w * h; i++) data.set(rgba, i * 4);
  return { width: w, height: h, data };
};

// A 20×20 author-sized button alone in a 400×300 window, and a dark-only grey text on the page.
const observation = (scheme) => {
  const bg = scheme === 'dark' ? [32, 32, 32] : [243, 243, 243];
  return {
    scheme,
    target: 24,
    viewport: { x: 0, y: 0, w: 400, h: 300 },
    capture: { x: 0, y: 0, w: 400, h: 300 },
    items: [
      { id: 1, x: 16, y: 16, w: 20, h: 20, control: true, sized: 'author', name: 'Close' },
      { id: 2, x: 16, y: 60, w: 200, h: 20, text: 'Hello', fg: scheme === 'dark' ? [255, 255, 255, 1] : [0, 0, 0, 1], bg, size: 14, weight: 400 },
      ...(scheme === 'dark' ? [{ id: 3, x: 16, y: 100, w: 200, h: 20, text: 'Dim', fg: [60, 60, 60, 1], fgFixed: true, bg, size: 14, weight: 400 }] : []),
    ],
  };
};

describe('check on the Windows host', () => {
  test('judges in px, and an undersized target with room around it passes, as on the web (WCAG 2.5.8)', () => {
    const obs = observation('light');
    const windows = judge(obs, null, { host: 'windows' });
    expect(windows.filter((f) => f.kind === 'target')).toEqual([]);
    // Without room around it, it is under the 24 px minimum, named in px.
    const crowded = { ...obs, items: [...obs.items, { id: 4, x: 38, y: 16, w: 20, h: 20, control: true, sized: 'author', name: 'Open' }] };
    const found = judge(crowded, null, { host: 'windows' }).filter((f) => f.kind === 'target');
    expect(found.map((f) => [f.id, f.detail.unit, f.detail.min])).toEqual([[1, 'px', 24], [4, 'px', 24]]);
    // iOS has no spacing exception.
    expect(judge(obs, null, { host: 'ios' }).some((f) => f.kind === 'target')).toBe(true);
  });

  test('checkOp observes and captures each scheme, settles after each change, and puts the scheme back', async () => {
    let scheme = 'light';
    const calls = [];
    const session = {
      host: 'windows',
      tagged: (r) => r,
      async prefer(facts) {
        calls.push(['prefer', facts['prefers-color-scheme']]);
        scheme = facts['prefers-color-scheme'];
        return {};
      },
      async clock(arg) {
        calls.push(['clock', arg]);
        return {};
      },
      async op(req) {
        if (req.op === 'check') {
          if (req.capture || req.release) throw new Error('UIKit capture hold must not reach Windows');
          calls.push(['check', scheme]);
          return observation(scheme);
        }
        if (req.op === 'tree') return { nodes: [{ id: 3, type: 'Text', props: { testId: 'dim' } }] };
        throw new Error(`unexpected op ${JSON.stringify(req)}`);
      },
      carrier: {
        async screenshot(path) {
          calls.push(['screenshot', scheme]);
          await Bun.write(path, encodePng(solid(400, 300, scheme === 'dark' ? [32, 32, 32, 255] : [243, 243, 243, 255])));
          return { screenshot: path, w: 400, h: 300 };
        },
      },
    };
    const res = await checkOp(session, ['both']);
    expect(res.check.map((r) => [r.scheme, r.findings.map((f) => f.kind)])).toEqual([['light', []], ['dark', ['contrast']]]);
    expect(res.check[1].findings[0].node).toBe('dim');
    expect(calls).toEqual([
      ['check', 'light'], ['screenshot', 'light'],
      ['prefer', 'dark'], ['clock', 'settle'], ['check', 'dark'], ['screenshot', 'dark'],
      ['prefer', 'light'], ['clock', 'settle'],
    ]);
    expect(res.text).toContain('windows');
  });
});
