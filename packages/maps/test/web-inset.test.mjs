// `mapInsetBottom` on the web: the zoom buttons and the attribution stand that many CSS px above the map's bottom
// edge, and the camera's centre is the middle of the area above it.
import { expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { suiteBrowser } from '../../../scripts/agent-launch.mjs';
import { roster } from '../web/index.js';

const mapSource = readFileSync(new URL('../web/index.js', import.meta.url), 'utf8');
const hostStyle = readFileSync(new URL('../../../host/web/index.html', import.meta.url), 'utf8').match(/<style>([\s\S]*?)<\/style>/)[1];

for (const [inset, expected] of [[0, 200], [120, 140], [400, 200], [600, 200]]) {
  test(`with an inset of ${inset} the centre's marker is drawn at y ${expected} on a 400-pixel map`, () => {
    // A fake element whose first child, the pin's svg and its path, is itself.
    const element = () => { const e = { dataset: {}, style: {}, setAttribute() {}, append() {} }; e.firstChild = e; return e; };
    const map = Object.assign(Object.create(roster['exact-map'].view.prototype), {
      centre: [37.8, -122.4], zoom: 15, maxZoom: 19, plain: true, size: { w: 400, h: 400 }, images: new Map(), selected: '',
      insetBottom: inset, markers: [{ id: 'pin', latitude: 37.8, longitude: -122.4 }],
      map: { ownerDocument: { createElement: element } }, tiles: { append() {} }, layer: { firstChild: null, insertBefore() {} },
    });
    map.draw();
    expect(Number.parseFloat(map.parts.get('pin').style.left)).toBeCloseTo(200, 6);
    expect(Number.parseFloat(map.parts.get('pin').style.top)).toBeCloseTo(expected, 6);
  });
}

test('the zoom buttons and the attribution stand above the inset, and go back down when it goes', async () => {
  const browser = await suiteBrowser();
  try {
    const page = await browser.newPage({ viewport: { width: 600, height: 600 } });
    await page.setContent('<exact-map id="map" style="position:absolute;left:100px;top:100px;width:400px;height:400px"></exact-map>');
    await page.addStyleTag({ content: hostStyle });
    await page.evaluate(async ({ source }) => {
      const { roster, implementation } = await import(`data:text/javascript,${encodeURIComponent(source)}`);
      window.warnings = [];
      const warn = console.warn;
      console.warn = (...args) => { window.warnings.push(args.join(' ')); warn.apply(console, args); };
      window.props = {
        latitude: '0', longitude: '0', zoomLevel: '15', mapInsetBottom: '120',
        markers: JSON.stringify([{ id: 'pin', latitude: 0, longitude: 0 }]),
      };
      window.map = new roster['exact-map'].view({
        element: document.getElementById('map'), implementation: implementation({ agent: true }), view: 1, props,
        events: { load() {}, change() {}, emit() {} },
      });
    }, { source: mapSource });
    await page.waitForFunction(() => map.size.w === 400);
    const read = () => page.evaluate(() => {
      const bottom = el => el.getBoundingClientRect().bottom;
      const pin = map.parts.get('pin');
      return {
        credit: 500 - bottom(map.credit), zoom: 500 - bottom(map.zoomBox),
        pin: Number.parseFloat(pin.style.top), camera: map.camera(),
      };
    });
    expect(await read()).toEqual({ credit: 120, zoom: 130, pin: 140, camera: { latitude: 0, longitude: 0, zoom: 15 } });

    await page.evaluate(() => map.setProps({ ...props, mapInsetBottom: undefined }));
    expect(await read()).toEqual({ credit: 0, zoom: 10, pin: 200, camera: { latitude: 0, longitude: 0, zoom: 15 } });

    await page.evaluate(() => map.setProps({ ...props, mapInsetBottom: '-8' }));
    const refused = await read();
    expect([refused.credit, refused.pin]).toEqual([0, 200]);
    expect(await page.evaluate(() => warnings)).toEqual(['exact-map: mapInsetBottom -8 is not a length of zero or more; using none']);
  } finally {
    await browser.close();
  }
}, 30_000);
