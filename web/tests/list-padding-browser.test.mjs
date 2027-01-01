// A keyed `scrollIntoView` keeps the `scroll-padding` of a vertical virtualized list clear.
import {expect, test} from 'bun:test';
import {publishedPages} from './support/published-pages.mjs';

const {published, publish, newPage} = publishedPages(process.env.EXACT_WINDOW_BROWSER ?? 'chromium');

// The place of a row of 40 px in a port of 200 px that keeps 30 px clear above and 10 px below.
const cases = [['start', 30], ['end', 150], ['center', 90], ['nearest', 150]];
const page = (row, behavior) => `component App:
${cases.map(([block], i) => `  action to${block}:
    scrollIntoView("rows", ${300 + i * 150}, block="${block}", behavior="${behavior}")
`).join('')}  action offset:
    scrollIntoView("rows", 100, block="start", offset=7)
  view:
    column width=300:
      list id="rows" testId="rows" virtualized=true listStyle="none" height=200 scroll-padding-top=30 scroll-padding-bottom=10 ${row}:
        for n in range(1000) key=n:
          text \`Row \${n}\` testId=\`row-\${n}\` height=40 ${behavior === 'smooth' ? 'scroll-margin-top=5 scroll-margin-bottom=3' : ''}
${[...cases.map(([block]) => 'to' + block), 'offset'].map(name => `      button "${name}" press=${name}\n`).join('')}`;

const place = (page, row) => page.evaluate(row => {
  const box = id => document.querySelector(`[data-testid="${id}"]`)?.getBoundingClientRect().top;
  return box(`row-${row}`) - box('rows');
}, row);

published('a fragment checks arrival against the host scroll padding', 'fragment-padding',
  `component App:
  state result = ""
  action done(status: string):
    result = status
  action jump:
    scrollIntoView("mark", block="start", behavior="instant", then=done)
  view:
    column:
      button "Jump" press=jump
      text result testId="result"
      view height=400 flex-shrink=0
      view id="mark" testId="mark" height=300 flex-shrink=0
`, null, async (page, mode, html) => {
    await page.setContent(`<!doctype html><section style="height:300px;overflow:auto;scroll-padding-top:10%">
      <div id="mount">${html}</div></section>`);
    await page.getByRole('button', {name: 'Jump'}).click();
    await page.waitForFunction(() => document.querySelector('[data-testid=result]').textContent);
    const top = await page.getByTestId('mark').evaluate(mark =>
      mark.getBoundingClientRect().top - mark.closest('section').getBoundingClientRect().top);
    expect(top).toBe(30);
    expect(await page.getByTestId('result').textContent()).toBe('arrived');
  }, ['--fragment', 'mount']);

const documentList = padding => `component App:
  state result = ""
  action done(status: string):
    result = status
  action jump:
    scrollIntoView("rows", 70, block="start", behavior="instant", then=done)
  view:
    column width=320:
      button "Jump" press=jump
      text result testId="result"
      list id="rows" virtualized=true display="block" max-height="none" estimated-item-height=40${padding}:
        for i in range(100) key=i:
          view height=40 testId=\`row-\${i}\`
`;

published('a keyed reveal reads padding added after publication', 'late-padding',
  documentList(''), '/', async page => {
    await page.setViewportSize({width: 800, height: 700});
    await page.evaluate(() => { document.documentElement.style.scrollPaddingTop = '10%'; });
    await page.getByRole('button', {name: 'Jump'}).click();
    await page.waitForFunction(() => document.querySelector('[data-testid=result]').textContent);
    expect(await page.getByTestId('row-70').evaluate(row => row.getBoundingClientRect().top)).toBe(70);
    expect(await page.getByTestId('result').textContent()).toBe('arrived');
  });

published('a zero divisor omits percentage scroll padding', 'zero-padding',
  `component App:
  state divisor = 2
  action clear:
    divisor = 0
  view:
    column:
      button "Clear" press=clear
      scroll height=200 testId="box" scroll-padding-top=\`calc(100% / \${divisor})\`:
        view height=400
`, '/', async page => {
    const padding = () => page.getByTestId('box').evaluate(box => getComputedStyle(box).scrollPaddingTop);
    expect(await padding()).toBe('50%');
    await page.getByRole('button', {name: 'Clear'}).click();
    expect(await padding()).toBe('auto');
  });

test('a reveal in a shadow root reports movement of the outer page', async () => {
  const {site} = publish('shadow-reveal', `component App:
  state result = ""
  action done(status: string):
    result = status
  action jump:
    scrollIntoView("mark", block="start", behavior="instant", then=done)
  view:
    column:
      button "Jump" press=jump
      text result testId="result"
      view height=900 flex-shrink=0
      view id="mark" height=800 flex-shrink=0
`, '--embed');
  const page = await newPage();
  try {
    await page.setContent('<!doctype html><div id="host"></div>');
    await page.evaluate(async code => {
      const {mount} = await import(URL.createObjectURL(new Blob([code], {type: 'text/javascript'})));
      mount(document.getElementById('host'), {shadow: true});
    }, await Bun.file(site + '/index.js').text());
    await page.getByRole('button', {name: 'Jump'}).click();
    await page.waitForFunction(() => document.querySelector('#host').shadowRoot.querySelector('[data-testid=result]').textContent);
    expect(await page.evaluate(() => scrollY)).toBeGreaterThan(800);
    expect(await page.getByTestId('result').textContent()).toBe('arrived');
  } finally {
    await page.close();
  }
}, 30000);

published('a keyed reveal reads the document padding from the site stylesheet', 'document-padding',
  documentList(' scroll-padding-top="10%"'), '/', async page => {
    await page.setViewportSize({width: 800, height: 600});
    await page.getByRole('button', {name: 'Jump'}).click();
    await page.waitForFunction(() => document.querySelector('[data-testid=result]').textContent);
    expect(await page.getByTestId('result').textContent()).toBe('arrived');
    expect(await page.getByTestId('row-70').evaluate(row => row.getBoundingClientRect().top)).toBe(64);
  }, [], {
    'app.json': JSON.stringify({app: {id: 'org.example.list', name: 'List'},
      host: {web: {head: [{link: {rel: 'stylesheet', href: '/assets/list.css'}}]}}}),
    'assets/list.css': 'html{scroll-padding-top:calc(10% + 4px)}',
  });

published('a reveal resolves percentage padding against the current scrollport', 'percent-padding',
  `component App:
  state height = 200
  state result = ""
  action done(status: string):
    result = status
  action jump:
    result = ""
    scrollIntoView("rows", 700, block="start", behavior="instant", then=done)
  action grow:
    height = 300
  action mark:
    result = ""
    scrollIntoView("mark", block="start", behavior="instant", then=done)
  view:
    column width=380:
      list id="rows" testId="rows" virtualized=true listStyle="none" height=height scroll-padding-top="calc(10% + 4px)" estimated-item-height=40:
        for i in range(1000) key=i:
          view testId=\`row-\${i}\` height=40
      scroll testId="box" height=120 scroll-padding-top="calc(25% - 2px)":
        view height=400 flex-shrink=0
        view id="mark" height=200 flex-shrink=0
      button "Jump" press=jump
      button "Grow" press=grow
      button "Mark" press=mark
      text result testId="result"
`, '/', async page => {
    const reveal = async name => {
      await page.getByRole('button', {name}).click();
      await page.waitForFunction(() => document.querySelector('[data-testid=result]').textContent);
      expect(await page.getByTestId('result').textContent()).toBe('arrived');
    };
    await reveal('Jump');
    expect(await place(page, 700)).toBe(24);
    await page.getByRole('button', {name: 'Grow'}).click();
    await reveal('Jump');
    expect(await place(page, 700)).toBe(34);
    await reveal('Mark');
    expect(await page.getByTestId('box').evaluate(box => box.scrollTop)).toBe(372);
    // WebKit can keep NaN in computed CSS. Compare with the browser's own jump.
    await page.addStyleTag({content: '[data-testid=rows]{scroll-padding-top:calc(10% + 0px / 0)!important}'});
    await reveal('Jump');
    const top = await place(page, 700);
    expect(top).toBeGreaterThanOrEqual(0);
    await page.getByTestId('row-700').evaluate(row => row.scrollIntoView({block: 'start'}));
    expect(top).toBe(await place(page, 700));
  });

for (const [kind, row, behavior] of [['fixed rows', 'estimated-item-height=40', 'instant'],
  ['measured rows', 'estimated-item-height=25', 'instant'], ['a smooth scroll', 'estimated-item-height=40', 'smooth']])
  published(`a keyed reveal keeps scroll-padding clear: ${kind}`, `padding-${kind.replaceAll(' ', '-')}`, page(row, behavior), '/', async page => {
    for (const [i, [block, top]] of cases.entries()) {
      await page.getByRole('button', {name: `to${block}`}).click();
      const wanted = behavior === 'smooth' ? [35, 147, 91, 147][i] : top;
      let at, last;
      // A smooth scroll passes near the place before it rests there.
      for (let tries = 0; tries < 60 && !(at === last && Math.abs(at - wanted) < 1); tries++) {
        await page.waitForTimeout(50);
        last = at;
        at = await place(page, 300 + i * 150);
      }
      expect(Math.round(at), block).toBe(wanted);
    }
    // An offset counts from the row itself.
    await page.getByRole('button', {name: 'offset'}).click();
    await page.waitForTimeout(100);
    expect(Math.round(await place(page, 100))).toBe(-7);
  });

const checkRow = async (page, id, top) => {
  const actual = await page.evaluate(async ([id, top]) => {
    const y = key => document.querySelector(`[data-testid="${key}"]`)?.getBoundingClientRect().top;
    // Let resize and the measured reveal run before accepting the initial window.
    let stable = 0, offset;
    const end = performance.now() + 5000;
    do {
      await new Promise(requestAnimationFrame);
      offset = y(id) - y('rows');
      stable = offset === top ? stable + 1 : 0;
    } while (stable < 5 && performance.now() < end);
    return offset;
  }, [id, top]);
  expect(actual, id).toBe(top);
};

published('an instant jump measures taller rows before aligning the bottom margin', 'measured-end',
  `component App:
  action jump:
    scrollIntoView("rows", 700, block="end", behavior="instant")
  view:
    column width=300:
      list id="rows" testId="rows" virtualized=true listStyle="none" height=200 estimated-item-height=20:
        for i in range(1000) key=i:
          view testId=\`row-\${i}\` height=80 margin-bottom=6 scroll-margin-bottom=9
      button "Jump" press=jump
`, '/', async page => {
    await page.getByRole('button', {name: 'Jump'}).click();
    await checkRow(page, 'row-700', 111);
  });

published('a smooth jump can arrive with the row beyond the mounted band', 'fixed-result',
  `component App:
  state result = "waiting"
  action done(status: string):
    result = status
  action jump:
    scrollIntoView("rows", 700, block="start", behavior="smooth", then=done)
  view:
    column width=300:
      list id="rows" testId="rows" virtualized=true listStyle="none" height=200 estimated-item-height=40:
        for i in range(1000) key=i:
          view testId=\`row-\${i}\` height=40 scroll-margin-top=1000
      button "Jump" press=jump
      text result testId="result"
`, '/', async page => {
    await page.getByRole('button', {name: 'Jump'}).click();
    await page.waitForFunction(() => document.querySelector('[data-testid=result]').textContent !== 'waiting');
    expect(await page.getByTestId('rows').evaluate(list => list.scrollTop)).toBe(27000);
    expect(await page.getByTestId('result').textContent()).toBe('arrived');
  });

published('a smooth reveal keeps a distant measured row mounted', 'measured-goal',
  `component App:
  action jump:
    scrollIntoView("rows", 700, block="start", behavior="smooth")
  view:
    column width=300:
      list id="rows" testId="rows" virtualized=true listStyle="none" height=200 scroll-padding-top=20 estimated-item-height=48:
        for i in range(1000) key=i:
          view testId=\`row-\${i}\` height=42 margin-top=6 scroll-margin-top=5
      button "Jump" press=jump
`, '/', async page => {
    expect(await page.getByTestId('row-700').count()).toBe(0);
    const mounted = await page.getByRole('button', {name: 'Jump'}).evaluate(async button => {
      const list = document.querySelector('[data-testid=rows]');
      const moved = new Promise(resolve => list.addEventListener('scroll', resolve, {once: true}));
      button.click();
      await moved;
      await new Promise(requestAnimationFrame);
      return !!list.querySelector('[data-testid=row-700]');
    });
    expect(mounted).toBe(true);
    await checkRow(page, 'row-700', 25);
  });

published('a remounted list restores a measured row or its surviving neighbor', 'restore-row',
  `use RestoringList, RestoringRow from "exact:lists"
component App:
  state keys: string[2000] = range(1999).map(i => i == 303 ? "|" : \`item-\${i}\`)
  state shown = true
  state short = false
  state query = ""
  action seek:
    scrollIntoView("rows", "item-301", block="start", offset=45, behavior="instant")
  action leave:
    shown = false
  action back(edit: string):
    if edit == "insert":
      keys = ["new"].concat(keys)
    elif edit == "shorten":
      short = true
    elif edit == "remove":
      keys = keys.filter(k => k != "item-301")
    elif edit == "tail":
      keys = keys.slice(0, 302).concat(["x|item-304|z", "%7C", "z"])
    elif edit == "replace":
      keys = range(2000).map(i => \`fresh-\${i}\`)
    elif edit == "reset":
      query = "other"
    shown = true
  view:
    column:
      RestoringList(name="rows", keys=keys, shown=shown, height=200, estimate=80, reset=query):
        for k in keys key=k:
          RestoringRow(item=k):
            view testId=k height=(short && k == "item-301" ? 30 : 80)
      if shown:
        button "Seek" press=seek
        button "Leave" press=leave
      else:
        for edit in ["insert", "shorten", "remove", "tail", "replace", "reset"] key=edit:
          button edit press=back(edit)
`, '/', async page => {
    const click = name => page.getByRole('button', {name, exact: true}).click();
    await click('Seek');
    await checkRow(page, 'item-301', -45);
    for (const [edit, key, top] of [['insert', 'item-301', -45], ['shorten', 'item-301', 0],
      ['remove', 'item-302', 0], ['tail', 'item-300', 0], ['reset', 'new', 0]]) {
      await click('Leave');
      await click(edit);
      await checkRow(page, key, top);
    }
    await page.getByTestId('rows').evaluate(e => { e.scrollTop = 160; });
    await checkRow(page, 'item-1', 0);
    await click('Leave');
    await click('replace');
    await checkRow(page, 'fresh-0', 0);
  });

published('restoration follows visible edits and forgets an empty return', 'restore-edits',
  `use RestoringList, RestoringRow from "exact:lists"
component App:
  state keys: string[2000] = ["a", "b", "c", "d", "e", "f", "g"]
  state shown = false
  state query = ""
  action edit(op: string):
    if op == "seek":
      scrollIntoView("rows", "b", block="start", offset=15, behavior="instant")
    elif op == "query":
      query = query == "" ? "other" : ""
    elif op == "swap":
      keys = ["a", "b", "d", "c", "e", "f", "g"]
    elif op == "drop":
      keys = keys.filter(k => k != "b")
    elif op == "empty":
      keys = []
    elif op == "fill":
      keys = ["a", "b", "c", "d", "e", "f", "g"]
    elif op == "insert":
      keys = ["new"].concat(keys)
    else:
      shown = !shown
  view:
    column:
      RestoringList(name="rows", keys=keys, shown=shown, height=200, estimate=80, reset=query):
        for k in keys key=k:
          RestoringRow(item=k):
            view testId=k height=80
      for op in ["toggle", "seek", "query", "swap", "drop", "empty", "fill", "insert"] key=op:
        button op press=edit(op)
`, '/', async page => {
    const run = async (...ops) => {
      for (const name of ops) await page.getByRole('button', {name, exact: true}).click();
    };
    await run('toggle', 'seek');
    await checkRow(page, 'b', -15);
    await run('query', 'query', 'toggle', 'toggle');
    await checkRow(page, 'a', 0);

    await run('seek');
    await checkRow(page, 'b', -15);
    await run('toggle', 'empty', 'toggle', 'fill');
    await checkRow(page, 'a', 0);

    await run('seek');
    await checkRow(page, 'b', -15);
    await run('swap', 'toggle', 'drop', 'toggle');
    await checkRow(page, 'd', 0);

    await run('query', 'toggle', 'toggle');
    await checkRow(page, 'a', 0);
    // Move the first row below the viewport edge to report a negative clip.
    await page.getByTestId('a').evaluate(e => {
      e.parentElement.style.transform = 'translateY(20px)';
      document.querySelector('[data-testid="rows"]').scrollTop = 1;
    });
    await checkRow(page, 'a', 19);
    await run('toggle', 'insert', 'toggle');
    await checkRow(page, 'a', 0);
  });

published('an offset restores the row when a computed height and a margin keep every row mounted', 'restore-all',
  `component App:
  state h = 100
  state result = ""
  action done(status: string):
    result = status
  action jump:
    scrollIntoView("rows", 40, block="start")
  action zero:
    scrollIntoView("rows", 40, offset=0, behavior="smooth", then=done)
  action again:
    scrollIntoView("rows", 40, offset=0, behavior="instant")
  action within:
    scrollIntoView("rows", 40, offset=7)
  view:
    column width=390:
      list id="rows" testId="rows" virtualized=true height=300 estimated-item-height=106 scroll-padding-top=20:
        for i in range(80) key=i:
          view height=h margin-top=6 scroll-margin-top=5 testId=\`row-\${i}\`
      button "Jump" press=jump
      button "Zero" press=zero
      button "Again" press=again
      button "Within" press=within
      text result testId="result"
`, '/', async page => {
    expect(await page.getByTestId('row-40').count()).toBe(1);
    await page.getByRole('button', {name: 'Zero'}).click();
    await page.waitForFunction(() => document.querySelector('[data-testid=result]').textContent);
    expect(await page.getByTestId('result').textContent()).toBe('arrived');
    expect(await place(page, 40)).toBe(6);
    const events = await page.getByRole('button', {name: 'Again'}).evaluate(async button => {
      let count = 0;
      const list = document.querySelector('#rows');
      list.addEventListener('scroll', () => count++, {once: true});
      button.click();
      // The browser delivers scroll events before the next animation frame.
      await new Promise(requestAnimationFrame);
      return count;
    });
    expect(events).toBe(0);
    for (const [name, top] of [['Jump', 25], ['Within', -1]]) {
      await page.getByRole('button', {name}).click();
      expect(await place(page, 40), name).toBe(top);
    }
  });

published('a saved strip position waits for the page and keeps its vertical offset', 'strip-page',
  `component App:
  state result = ""
  action done(status: string):
    result = status
  action slide:
    scrollIntoView("shelf", 1, inline="start", offset=0, then=done)
  action within:
    result = ""
    scrollIntoView("shelf", 40, block="nearest", offset=7, behavior="instant", then=done)
  view:
    column width=390:
      button "Slide" press=slide
      button "Within" press=within
      text result testId="result" height=24
      view height=1500
      list id="shelf" testId="shelf" virtualized=true display="flex" height=100 gap=14 estimated-item-width=100 scroll-padding-left=20 overflow-x="scroll" overflow-y="hidden":
        for i in range(1000) key=i:
          view width=100 height=200 flex-shrink=0 testId=\`card-\${i}\`
      view height=1000
`, '/', async page => {
    // Only the page animates. The strip itself can arrive in the first frame.
    await page.addStyleTag({content: 'html{scroll-behavior:smooth}'});
    expect(await page.getByTestId('card-40').count()).toBe(0);
    const restore = async name => {
      await page.getByRole('button', {name}).evaluate(button => button.click());
      const at = await page.waitForFunction(() => {
        const result = document.querySelector('[data-testid=result]').textContent;
        const list = document.querySelector('#shelf');
        return result && [result, list.scrollLeft, list.scrollTop, list.getBoundingClientRect().top];
      });
      return at.jsonValue();
    };
    expect(await restore('Slide')).toEqual(['arrived', 114, 0, 0]);
    await page.getByTestId('shelf').evaluate(node => { node.scrollTop = 36; });
    expect(await restore('Within')).toEqual(['arrived', 4567, 36, 0]);
  });

for (const height of [0, 300]) {
  published(`saved offsets with every row mounted, height ${height || 'auto'}`, `saved-${height}`,
    `component App:
  state h = 100
  state result = ""
  action done(status: string):
    result = status
  action jump:
    result = ""
    scrollIntoView("rows", 40, behavior="instant", then=done)
  action glide:
    result = ""
    scrollIntoView("rows", 60, offset=0, behavior="smooth", then=done)
  action restore(key: number, by: number):
    result = ""
    scrollIntoView("rows", key, offset=by, behavior="instant", then=done)
  view:
    column width=390:
      button "Jump" press=jump
      button "Glide" press=glide
      button "Zero" press=restore(40, 0)
      button "Within" press=restore(40, 7)
      button "Beyond" press=restore(40, 300)
      button "End" press=restore(79, 0)
      text result height=24 testId="result"
      list id="rows" testId="rows" virtualized=true ${height ? 'height=300' : 'display="block" max-height="none"'} estimated-item-height=106 scroll-padding-top=20:
        for i in range(80) key=i:
          view height=h margin-top=6 scroll-margin-top=5 testId=\`row-\${i}\`
`, '/', async page => {
      for (const visit of ['open', 'reload', 'back']) {
        if (visit === 'reload') await page.reload();
        if (visit === 'back') {
          await page.goto('about:blank');
          await page.goBack();
        }
        if (!height) await page.evaluate(visit => {
          document.documentElement.style.scrollPaddingTop = '20px';
          // Body overflow applies to the viewport.
          if (visit === 'reload') document.body.style.cssText = 'height:300px;overflow:hidden';
          if (visit === 'back') {
            // A static wrapper cannot scroll an absolutely positioned list.
            const style = document.head.appendChild(document.createElement('style'));
            style.textContent = `
              :has(> #rows) { position: static !important; display: block !important; height: 40px; overflow: auto }
              #rows { position: absolute !important; top: 200px }`;
          }
        }, visit);
        expect(await page.locator('[data-testid^="row-"]').count()).toBe(80);
        await page.getByRole('button', {name: 'Jump'}).evaluate(button => button.click());
        await page.waitForFunction(() => document.querySelector('[data-testid=result]').textContent);
        expect(height ? await place(page, 40) : await page.getByTestId('row-40').evaluate(row =>
          row.getBoundingClientRect().top)).toBe(25);
        for (const [name, offset] of [['Zero', 0], ['Within', 7], ['Beyond', 300], ['End', null]]) {
          await page.getByRole('button', {name}).evaluate(button => button.click());
          await page.waitForFunction(() => document.querySelector('[data-testid=result]').textContent);
          const [position, edge, limit] = await page.evaluate(height => {
            const list = document.querySelector('#rows');
            const port = height ? list : document.scrollingElement;
            const top = list.getBoundingClientRect().top;
            const row = document.querySelector('[data-testid=row-40]');
            return [height ? list.scrollTop : -top, row.getBoundingClientRect().top - (height ? top : 0),
              port.scrollHeight - port.clientHeight - port.scrollTop];
          }, height);
          if (offset === null) expect(limit, visit).toBe(0);
          else expect([position, edge], visit + name).toEqual([40 * 106 + offset, 6 - offset]);
          expect(await page.getByTestId('result').textContent()).toBe('arrived');
        }
      }
      if (!height) {
        for (const nested of [true, false]) {
          await page.reload();
          await page.evaluate(nested => {
            if (nested) {
              // Visible overflow adds to scrollHeight but only the enclosing box can move the row.
              const style = document.head.appendChild(document.createElement('style'));
              style.textContent = `
                button { height: 24px }
                #rows { height: 300px !important; overflow: visible !important }
                :has(> #rows) { display: block !important; height: 300px; overflow: auto; border: 5px solid; margin-top: 80px }`;
            } else {
              document.documentElement.style.overflow = 'clip visible';
              document.body.style.cssText = 'height:300px;overflow:auto';
            }
          }, nested);
          await page.getByRole('button', {name: 'Within'}).evaluate(button => button.click());
          await page.waitForFunction(() => document.querySelector('[data-testid=result]').textContent);
          expect(await page.getByTestId('row-40').evaluate((row, nested) => {
            const port = nested ? document.querySelector('#rows').parentElement : document.body;
            return row.getBoundingClientRect().top - port.getBoundingClientRect().top - port.clientTop;
          }, nested)).toBe(-1);
          expect(await page.getByTestId('result').textContent()).toBe('arrived');
        }
        await page.reload();
        await page.getByRole('button', {name: 'Glide'}).evaluate(button => {
          button.click();
          document.querySelector('[data-testid=row-60]').remove();
        });
        await page.waitForFunction(() => document.querySelector('[data-testid=result]').textContent);
        expect(await page.getByTestId('result').textContent()).toBe('removed');
      }
    });
}
