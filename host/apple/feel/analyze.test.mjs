import { expect, test } from 'bun:test';
import { analyze, measures, measuresReport } from './analyze.mjs';

// A tap that opened a row while the list moved 4 pt a frame toward its start from offset `from`, 0.1 s in (content
// 1,456 pt in a 700 pt port: its end is at 756).
const tapTrace = (from) => {
  const list = { id: 2, cls: 'ScrollView', cs: [400, 1456], reach: true, shown: true, frame: [0, 100, 400, 700], inset: [0, 0, 0, 0], off: [0, 0] };
  const frames = Array.from({ length: 20 }, (_, i) => ({
    t: 100 + i / 60, dt: 1000 / 60, v: 2, oy: from - 4 * i, it: 0, ib: 0, ch: 1456, bh: 700, mv: 1, busy: 1, own: 0, c: 100 + i / 60 + 0.001,
  }));
  const t = { hello: { media: 100, wall: 0, maxFps: 60 }, frames, touches: [{ t: 100.1, ph: 'began' }, { t: 100.16, ph: 'ended' }],
    scans: [{ t: 99, views: [list] }, { t: 101, views: [{ ...list, shown: false }] }], blanks: [], bchecks: [], checked: [], wheres: [] };
  return analyze(t, { gestures: [{ name: 'tap-decelerating', kind: 'tap', start: 100, end: 300 }], listId: 2 }).tapToStop;
};

// Past its end the list takes the touch as a tap, as UIKit does (a collection view selects the row): nothing to judge.
test('a tap while the list bounces back from its end is not judged', () => {
  expect(tapTrace(800)).toMatchObject({ pastEnd: true, activated: true, verdict: { stop: 'n/a' } });
  expect(tapTrace(700)).toMatchObject({ pastEnd: false, activated: true, verdict: { stop: 'bad' } });
});

// A measured step's window: the frames in it, its late frames and whose their sampled time was; frames and samples
// outside the window are not counted.
test('a measured step counts its window alone', () => {
  const t = {
    hello: { media: 100, wall: 0, maxFps: 60 },
    frames: [
      { t: 99.9, dt: 16.7, busy: 50 },
      { t: 100.1, dt: 16.7, busy: 4 }, { t: 100.2, dt: 100, busy: 80 }, { t: 100.3, dt: 16.7, busy: 3 },
      { t: 103, dt: 200, busy: 150 },
    ],
    wheres: [
      { t: 100.2, dt: 100, ms: { 'Exact host · UIKit': 60, 'app code · maps': 15 } },
      { t: 103, dt: 200, ms: { 'app JS': 150 } },
    ],
  };
  const [m] = measures(t, [{ name: 'measure tap "Info"', kind: 'measure', start: 0, end: 1000 }, { name: 'step tap', kind: 'tap', start: 0, end: 10 }]);
  expect(m.step).toBe('tap "Info"');
  expect(m.busyMs).toBe(87);
  expect(m.lateFrames).toBe(1);
  expect(m.lateMs).toBe(83);
  expect(m.by.map((b) => [b.who, b.ms])).toEqual([['Exact host', 60], ['app code', 15]]);
  expect(measuresReport([m])).toContain('Exact host 60 ms (in UIKit 60) · app code 15 ms (in maps 15)');
  expect(measures({ ...t, hello: null }, [])).toEqual([]);
});
