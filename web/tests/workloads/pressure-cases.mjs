import {expect, test} from 'bun:test';
import {full, suite, summarize} from './browser.mjs';
import {scenarios, verify, verifyMoves, measure, respond} from './pressure.mjs';

test('inbox load rejects stale counts, lost moves and displaced selection', () => {
  const result = {ids: [1, 2, 3], cursor: 3, unread: 101, rows: 200};
  verifyMoves(result, 3, 1);
  for (const change of [{ids: [1, 3]}, {ids: [1, 1, 3]}, {cursor: 2}, {unread: 100}, {rows: 201}]) {
    expect(() => verifyMoves({...result, ...change}, 3, 1)).toThrow();
  }
});

test('inbox load rejects stale replies, shifted rows, lost edits, incomplete messages and idle pressure', () => {
  const ids = Array.from({length: 200}, (_, i) => i - 1);
  const seeds = [
    ['search', {term: '123', query: '123', ids: [123]}, [{term: '12'}, {ids: []}]],
    [
      'mutate',
      {ids, n: 1, before: 'row-1', after: 'row-1', expected: 'row-1', height: 32, wanted: 32},
      [{ids: ids.slice(1)}, {ids: ids.toReversed()}, {after: 'row-2'}, {height: 64}],
    ],
    [
      'resize',
      {width: 900, widths: [160, 360, 380], focused: true, draft: 'Pending', caret: 3},
      [{widths: [68, 360, 472]}, {widths: [160, 360, 0]}, {focused: false}, {caret: 1}, {draft: ''}],
    ],
    [
      'rich',
      {count: 80, images: 80, end: true, bold: true, italic: true},
      [{count: 79}, {images: 79}, {end: false}, {bold: false}, {italic: false}],
    ],
    [
      'session',
      {
        cursor: 0,
        rows: 200,
        closed: true,
        draft: 'Now',
        expected: 'Now',
        started: 100,
        origin: 100,
        search: '',
        remote: '',
        focused: true,
      },
      [
        {cursor: 4},
        {rows: 12},
        {closed: false},
        {draft: 'Then'},
        {origin: 101},
        {search: '19'},
        {remote: '19'},
        {focused: false},
      ],
    ],
    ['pressure', {first: 1, last: 2}, [{first: 0}, {last: 1}]],
  ];
  for (const [scenario, good, changes] of seeds) {
    verify(scenario, good);
    for (const change of changes) {
      expect(() => verify(scenario, {...good, ...change})).toThrow();
    }
  }
});

test('inbox load combines timing batches without losing a tail or counting a sample twice', () => {
  const first = {delays: [101, 1], longFrames: [64]};
  const last = {delays: Array.from({length: 18}, (_, i) => i + 2), longFrames: [55, 58]};
  const expected = {inputs: 20, inputToSecondFrameMs: [10, 19, 101], longFrames: 3, worstLongFrameMs: 64};
  expect(summarize(first, last)).toEqual(expected);
  expect(summarize(last)).not.toEqual(expected);
  expect(summarize(first, first, last)).not.toEqual(expected);
});

for (const scenario of Object.keys(scenarios)) {
  test(
    'inbox load ' + scenario,
    async () => {
      let cycles, previous;
      let requests = 0, repeated = 0;
      function recordQuery(request) {
        const query = new URL(request.url).searchParams.get('q');
        if (query !== null) {
          requests++;
          if (query === previous) repeated++;
          previous = query;
        }
        return respond(request);
      }
      const visits = await suite.run('pressure', async page => {
        const result = await measure(page, scenario, full);
        if (scenario === 'session') {
          cycles = result.cycles;
          expect(await page.evaluate('report().inputs')).toBe(0);
        }
        return result;
      }, {api: scenario === 'session' ? recordQuery : respond});
      if (scenario === 'session') {
        // A repeated query would let the previous answer satisfy the next wait.
        expect(requests).toBe(cycles);
        expect(repeated).toBe(0);
        // Each cycle opens and closes the thread, edits the draft, types and clears a search.
        expect(visits[0].inputs).toBe(5 * cycles);
      }
    },
    scenario === 'session' ? 3720000 : 120000,
  );
}
test('inbox load sizes a pane in CSS without replacing rows or writing styles at a breakpoint', async () => {
  await suite.run('pressure', async ({evaluate, size, frame}) => {
    const start = await evaluate(`(async () => {
      const source = await (await fetch('/')).text();
      window.pane = node('folders');
      window.kept = node('pick-3');
      window.styleWrites = 0;
      window.watcher = new MutationObserver(records => styleWrites += records.length);
      watcher.observe(pane, {attributes:true, attributeFilter:['style']});
      const sizing = [...document.querySelectorAll('style')]
        .filter(sheet => sheet.textContent.includes('@media (width >= 840px)'));
      const isolated = css => css.includes('[data-exact-size=') && !css.includes('data-exact-layout') && !css.includes('body{');
      const media = sizing.length === 1 && isolated(sizing[0].textContent);
      const merged = isolated(sizing[0]?.textContent + 'body{margin:0}');
      return {media, merged,
        resize: source.includes("addEventListener('resize',platformChanged)"),
        guard: source.includes('exactViewportPending')};
    })()`);
    const widths = [];
    for (const w of [839, 840, 841, 840, 839]) {
      await size(w, 720);
      await frame();
      widths.push(await evaluate("node('folders').offsetWidth"));
    }
    const result = await evaluate(`(() => {
      const writes = styleWrites;
      pane.style.width = '1px';
      const seeded = writes + watcher.takeRecords().length;
      watcher.disconnect();
      return {writes, seeded, same: pane === node('folders') && kept === node('pick-3')};
    })()`);
    expect(widths).toEqual([68, 160, 160, 160, 68]);
    expect(result).toEqual({writes: 0, seeded: 1, same: true});
    expect(start).toEqual({media: true, merged: false, resize: false, guard: false});
    return result;
  }, {api: respond});
}, 30000);

test('inbox load applies a strict height comparison on either side of the breakpoint', async () => {
  await suite.run('pressure', async ({evaluate, size, frame}) => {
    const readings = [];
    for (const height of [719, 720, 721, 719]) {
      await size(840, height);
      await frame();
      readings.push(await evaluate("[node('folders').offsetWidth, node('folders').offsetHeight]"));
    }
    expect(readings).toEqual([[160, 510], [160, 530], [160, 530], [160, 510]]);
    return readings;
  }, {api: respond, transform: source => source.replace(
    'column width=(viewport.width',
    'column height=(viewport.height < 720 ? 510 : 530) width=(viewport.width',
  )});
}, 30000);

test('inbox load keeps a displayed viewport size and the pane in one resize turn', async () => {
  for (const dev of [false, true]) {
    await suite.run('pressure', async ({evaluate, size, frame, wait}) => {
      const css = await evaluate("node('folders').hasAttribute('data-exact-size')");
      expect(css).toBe(false);
      if (dev) expect(await evaluate("fetch('/regions/missing.js').then(r => r.status)")).toBe(404);
      const readings = [];
      for (const width of [839, 840, 841, 839]) {
        await size(width, 720);
        await frame();
        await wait("text('extent') === '" + width + "'");
        readings.push(await evaluate("[text('extent'), node('folders').offsetWidth]"));
      }
      expect(readings).toEqual([['839', 68], ['840', 160], ['841', 160], ['839', 68]]);
      return readings;
    }, {api: respond, dev, transform: source => source.replace('text "Sent"', 'text viewport.width.toString() testId="extent"')});
  }
}, 30000);

test('inbox load reuses every row outside the old and new selection', async () => {
  for (const [size, local] of [[8, false], [64, false], [8, true]]) {
    await suite.run('pressure', async ({evaluate}) => {
      const result = await evaluate(`(() => {
        const rows = () => Array.from(node('rows').querySelectorAll('[data-testid^="row-"]'));
        const changed = (before, after) => after.filter((row, i) => row !== before[i]).length;
        function press(id) {
          const before = rows().map(el => el._row);
          node(id).click();
          const after = rows().map(el => el._row);
          const extra = after.slice();
          extra[7] = {...extra[7]};
          return [changed(before, after), changed(before, extra)];
        }
        const first = press('pick-3');
        const refused = press('pick-6');
        const selected = text('current');
        const moves = [first, press('pick-5'), press('expand-4'), press('expand-3')];
        const active = rows().filter(el => el.style.backgroundColor === 'rgb(199, 227, 252)');
        return {
          count: rows().length, refused, selected, moves, active: active.map(el => el.dataset.testid),
          heights: [node('row-3').offsetHeight, node('row-4').offsetHeight],
          labels: [text('expand-3'), text('expand-4')],
        };
      })()`);
      expect(result).toEqual({
        count: size, refused: [0, 1], selected: '3', moves: [[2, 3], [2, 3], [1, 2], [2, 3]], active: ['row-5'],
        heights: [64, 32], labels: ['Less', 'More'],
      });
      return result;
    }, {transform(source) {
      // Refuse selection 6 while preparing the reader, after preparing the list.
      const rows = source.replace('range(200)', 'range(' + size + ')')
        .replace('text draft testId="preview"', 'text range(5 - current).length.toString()');
      return local ? rows.replace(/^  resource answer.*|^  derive result.*|^ +text .*testId="remote"$/gm, '')
        .replace(/derive visible = .*/, 'derive visible = rows') : rows;
    }});
  }
}, 30000);

test('inbox load preserves duplicate keys and direct selector reads', async () => {
  for (const direct of [false, true]) {
    await suite.run('pressure', async ({evaluate}) => {
      const result = await evaluate(`(() => {
        const nodes = Array.from(node('rows').querySelectorAll('[data-testid="row-1"]'));
        nodes[1].querySelector('button').click();
        const active = nodes.map(n => n.style.backgroundColor);
        node('pick-2').click();
        return {
          active, retained: nodes.map(n => n.isConnected), keys: new Set(nodes.map(n => n.dataset.k)).size,
          labels: nodes.map(n => n.querySelector('button').textContent),
          cleared: nodes.map(n => n.style.backgroundColor),
        };
      })()`);
      const label = direct ? 'Thread 1 / 2' : 'Thread 1';
      expect(result).toEqual({
        active: Array(2).fill('rgb(199, 227, 252)'), retained: [true, true], keys: 2,
        labels: [label, label], cleared: Array(2).fill('rgb(255, 255, 255)'),
      });
      return result;
    }, {transform(source) {
      const rows = source.replace('range(200).map(i => i - delivered)', '[1, 1, 2, 3]');
      return direct ? rows.replace('Thread ${i}', 'Thread ${i} / ${current}') : rows;
    }});
  }
}, 30000);

test('inbox load keeps a selection change off untouched DOM siblings', async () => {
  for (const size of [8, 64]) {
    await suite.run('pressure', async ({evaluate}) => {
      const result = await evaluate(`(() => {
        const list = node('rows');
        const rows = () => Array.from(list.querySelectorAll('[data-testid^="row-"]'));
        node('pick-1').click();
        const before = rows();
        const visited = new Set();
        const next = Object.getOwnPropertyDescriptor(Node.prototype, 'nextSibling').get;
        for (const row of before) {
          Object.defineProperty(row, 'nextSibling', {configurable: true, get() {
            visited.add(this);
            return next.call(this);
          }});
        }
        const untouched = () => [...visited].filter(n => n !== before[1] && n !== before[5]).length;
        let clean, seeded;
        try {
          node('pick-5').click();
          clean = untouched();
          void before[3].nextSibling;
          seeded = untouched();
        } finally {
          for (const row of before) delete row.nextSibling;
        }
        node('deliver').click();
        const after = rows();
        return {
          clean, seeded, first: after[0].dataset.testid, kept: after[6] === before[5],
          removed: !before.at(-1).isConnected, count: after.length, current: text('current'),
        };
      })()`);
      expect(result).toEqual({
        clean: 0, seeded: 1, first: 'row--1', kept: true, removed: true, count: size, current: '5',
      });
      return result;
    }, {transform: source => source.replace('range(200)', 'range(' + size + ')')});
  }
}, 30000);

test('inbox load writes new row attributes without reading them first', async () => {
  await suite.run('pressure', async ({evaluate}) => {
    const result = await evaluate(`(() => {
      const created = new Set();
      const create = document.createElement, get = Element.prototype.getAttribute;
      let reads = 0;
      try {
        document.createElement = function(...args) {
          const el = create.apply(this, args);
          created.add(el);
          return el;
        };
        Element.prototype.getAttribute = function(name) {
          if (created.has(this) && !this.hasAttribute(name)) reads++;
          return get.call(this, name);
        };
        node('deliver').click();
        const clean = reads;
        const first = node('row--1');
        first.getAttribute('data-missing');
        return {clean, seeded: reads, created: created.has(first), height: first.offsetHeight, label: text('pick--1')};
      } finally {
        document.createElement = create;
        Element.prototype.getAttribute = get;
      }
    })()`);
    expect(result).toEqual({clean: 0, seeded: 1, created: true, height: 32, label: 'Thread -1'});
    return result;
  });
}, 30000);

test('inbox load puts plain row labels directly on buttons and keeps authored children', async () => {
  for (const [authored, style, display] of [
    [false, '', ''],
    [true, '', 'flex'],
    [false, ' display="flex"', 'flex'],
    [false, ' width=74', 'flex'],
  ]) {
    await suite.run('pressure', async ({evaluate}) => {
      const result = await evaluate(`(async () => {
        const cold = new DOMParser().parseFromString(await (await fetch('/')).text(), 'text/html');
        // The cold document has no browsing context. Resolve the generated
        // class rules there, then check the live cascade after activation.
        const sheet = new CSSStyleSheet();
        sheet.replaceSync([...cold.querySelectorAll('style')].map(el => el.textContent).join(' '));
        const declared = (el, key) => {
          if (!el) return null;
          const rules = [...sheet.cssRules].filter(r => r.selectorText && el.matches(r.selectorText));
          const value = el.style[key] || rules.map(r => r.style[key]).filter(Boolean).at(-1) || '';
          return value && el.ownerDocument === document ? getComputedStyle(el)[key] : value;
        };
        const read = root => ['pick-3', 'expand-3'].map(id => {
          const button = root.querySelector('[data-testid="'+id+'"]');
          const label = button.firstElementChild;
          return [button.textContent, button.childElementCount, label?.dataset.testid, declared(label, "fontWeight"), declared(button, "display")];
        });
        const initial = read(document);
        node('expand-3').click();
        const expanded = read(document);
        const more = node('expand-3'), before = more.style.display;
        more.style.display = declared(more, 'display') ? 'block' : 'flex';
        const changedDisplay = read(document);
        more.style.display = before;
        const button = node('pick-3'), extra = document.createElement('div');
        extra.append(button.firstChild);
        button.append(extra);
        return {cold: read(cold), initial, expanded, changedDisplay, seeded: read(document)};
      })()`);
      const labels = value => authored
        ? [['<Thread & 3>', 1, 'nested-3', '', ''], [value, 1, null, '700', display]]
        : [['<Thread & 3>', 0, null, null, ''], [value, 0, null, null, display]];
      expect(result.cold).toEqual(labels('More'));
      expect(result.initial).toEqual(labels('More'));
      expect(result.expanded).toEqual(labels('Less'));
      expect(result.changedDisplay).not.toEqual(labels('Less'));
      expect(result.seeded).not.toEqual(labels('Less'));
      return result;
    }, {api: respond, transform: source => source.replace('range(200)', 'range(8)')
      .replace('button press=expand(i)', 'button press=expand(i)' + style)
      .replace('text `Thread ${i}`', 'text `<Thread & ${i}>`' + (authored ? ' testId=`nested-${i}`' : ''))
      .replace(' : "More")', ' : "More")' + (authored ? ' font-weight=700' : ''))});
  }
}, 30000);

test('inbox load reuses descriptions across a filter only while their source and comparisons agree', async () => {
  for (const size of [8, 128]) {
    await suite.run('pressure', async ({evaluate, call, wait}) => {
      const search = async term => {
        await evaluate("node('search').focus(); node('search').select()");
        await call('Input.insertText', {text: term});
        await wait("text('remote') === " + JSON.stringify(term));
      };
      await evaluate(`{
        window.descriptions = () => Array.from(node('rows').querySelectorAll('[data-testid^="row-"]'), n => n._row);
        node('expand-3').click();
        window.initial = descriptions();
        window.slots = () => node('rows')._slots.values().next().value._slots;
        window.outgoing = slots();
        window.copied = new Map(outgoing);
        window.previous = node('pick-5');
        window.survivor = node('pick-2');
      }`);
      await search('2');
      await evaluate("node('pick-2').click(); node('expand-2').click()");
      await search('22');
      await search('2');
      const partial = await evaluate(`({
        same:node('row-2')._row === initial[2], height:node('row-2').offsetHeight,
        current:text('current'), count:descriptions().length,
        returned:descriptions().filter(row => initial.includes(row)).length
      })`);
      await search('');
      const restored = await evaluate(`(() => {
        const rows = descriptions();
        const changed = list => list.flatMap((row,i) => row === initial[i] ? [] : [i]);
        const extra = rows.slice();
        extra[5] = {...extra[5]};
        previous.click();
        survivor.click();
        return {
          changed:changed(rows), seeded:changed(extra),
          unused:outgoing.size, seededUnused:copied.size, live:slots().size, current:text('current'),
          colors:[0,2].map(i=>node('row-'+i).style.backgroundColor),
          heights:[2,3].map(i=>node('row-'+i).offsetHeight),
          fresh:!previous.isConnected && previous !== node('pick-5') && !survivor.isConnected,
          focused:document.activeElement === node('search')
        };
      })()`);
      await search('2');
      await evaluate("node('deliver').click()");
      await search('');
      const shifted = await evaluate(`(() => {
        const stale = node('row-5')._row === initial[5];
        node('pick-5').click();
        return {stale, first:descriptions()[0].attrs['data-testid'], current:text('current')};
      })()`);
      expect(restored).toEqual({
        changed:[0,2,3], seeded:[0,2,3,5], current:'2', heights:[64,32],
        unused:0, seededUnused:size, live:size,
        colors:['rgb(255, 255, 255)','rgb(199, 227, 252)'], fresh:true, focused:true
      });
      const count = Array.from({length:size}, (_,i)=>i).filter(i=>String(i).includes('2')).length;
      expect(partial).toEqual({same:false, height:64, current:'2', count, returned:count-1});
      expect(shifted).toEqual({stale:false, first:'row--1', current:'5'});
      return {partial, restored, shifted};
    }, {api:respond, transform: source => source.replace('range(200)', 'range(' + size + ')')});
  }
}, 30000);

test('inbox load restores a batch with one set of fixed button attributes', async () => {
  for (const [size, less, more] of [[8, 'Less', 'More'], [128, 'Less', 'More'], [8, '', 'More'], [8, 'Less', '']]) {
    await suite.run('pressure', async ({evaluate, call, wait}) => {
      await evaluate(`{
        node('expand-0').click();
        window.departing = node('pick-6');
        window.survivor = node('pick-2');
        window.rowKeys = () => Array.from(node('rows').querySelectorAll('[data-k]'), el => el.dataset.k);
        window.initialKeys = rowKeys();
        node('search').focus();
      }`);
      await call('Input.insertText', {text: '2'});
      await wait("text('remote') === '2' && !node('pick-5')");
      await evaluate(`{
        node('search').select();
        window.fixed = 0;
        window.styles = 0;
        window.liveCopies = 0;
        window.attributeArrays = 0;
        window.listNames = Object.keys;
        Object.keys = attrs => {
          if (/^(row|pick|expand)-/.test(attrs?.['data-testid'])) attributeArrays++;
          return listNames(attrs);
        };
        window.labels = new Map();
        window.clone = Node.prototype.cloneNode;
        Node.prototype.cloneNode = function(deep) {
          if (this.isConnected) liveCopies++;
          const copy = clone.call(this, deep);
          const pick = copy.querySelector?.('[data-testid^="pick-"]');
          if (pick) labels.set(pick, pick.firstChild);
          return copy;
        };
        window.write = Element.prototype.setAttribute;
        Element.prototype.setAttribute = function(name, value) {
          if (this.localName === 'button' && name === 'type') fixed++;
          if (!this.isConnected && name === 'style') styles++;
          return write.call(this, name, value);
        };
      }`);
      await call('Input.insertText', {text: ''});
      await wait("text('remote') === '' && !!node('pick-5')");
      const result = await evaluate(`(() => {
        const actual = fixed, live = liveCopies, writes = styles;
        const arrays = attributeArrays;
        Object.keys(node('pick-5')._row.attrs);
        Object.keys = listNames;
        node('row-2').cloneNode(true);
        Node.prototype.cloneNode = clone;
        document.createElement('div').setAttribute('style', 'height:32px');
        node('pick-5').setAttribute('type','button');
        Element.prototype.setAttribute = write;
        const selected = i => node('row-'+i).style.backgroundColor === 'rgb(199, 227, 252)';
        const rows = Array.from(node('rows').querySelectorAll('[data-testid^="row-"]'));
        const keys = rowKeys();
        const initial = [selected(0), selected(5), text('expand-0'), text('expand-5')];
        const focused = document.activeElement === node('search');
        node('pick-5').click();
        node('expand-3').click();
        departing.click();
        const pick = node('pick-5');
        const reused = () => labels.has(pick) && labels.get(pick) === pick.firstChild;
        const originalText = reused();
        pick.replaceChildren(document.createTextNode(pick.textContent));
        return {
          arrays, seededArrays: attributeArrays,
          originalText, replacedText: reused(),
          writes, seededWrites: styles, actual, seeded: fixed, live, seededLive: liveCopies, initial, focused, kept: node('pick-2') === survivor,
          restored: keys.every((key,i) => key === initialKeys[i]),
          fresh: !departing.isConnected && node('pick-6') !== departing,
          labels: rows.every((row,i) => row.dataset.testid === 'row-'+i && text('pick-'+i) === 'Thread '+i),
          keyed: rows.every((row,i) => {
            const pick = node('pick-'+i), expand = node('expand-'+i);
            return row.firstElementChild === pick && row.lastElementChild === expand &&
              [row, pick, expand].every(el => !!el.dataset.k) && row.querySelectorAll('*').length === 2;
          }),
          keys: new Set(keys).size, count: rows.length, active: [selected(0), selected(5), text('current')],
          changed: [text('expand-0'), text('expand-3')],
          heights: [node('row-0').offsetHeight, node('row-3').offsetHeight],
          weights: [node('pick-1').style.fontWeight, node('pick-'+(rows.length-1)).style.fontWeight],
        };
      })()`);
      expect(result).toEqual({
        arrays: 0, seededArrays: 1,
        // Two row states and one or two text weights. The static expand
        // button uses the shared stylesheet and requires no style write.
        writes: size > 100 ? 4 : 3, seededWrites: size > 100 ? 5 : 4,
        actual: 2, seeded: 3, live: 0, seededLive: 1, initial: [true, false, less, more], focused: true,
        restored: true, originalText: true, replacedText: false,
        kept: true, fresh: true, labels: true, keyed: true, keys: size * 3, count: size, active: [false, true, '5'],
        changed: [more, less], heights: [32, 64], weights: ['700', size > 100 ? '400' : '700'],
      });
      return result;
    }, {api: respond, transform: source => source.replace('range(200)', 'range(' + size + ')')
      .replace('"Less" : "More"', JSON.stringify(less) + ' : ' + JSON.stringify(more))});
  }
}, 30000);

test('inbox load keeps numeric keys and occurrence numbers without encoding numbers or parent paths', async () => {
  await suite.run('pressure', async ({evaluate}) => {
    const result = await evaluate(`(() => {
      const rows = () => Array.from(node('rows').querySelectorAll('[data-testid^="row-"]'));
      const initial = rows();
      const stringify = JSON.stringify;
      const keys = () => rows().map(el => el.dataset.k.slice(el.dataset.k.indexOf('[')));
      const original = keys();
      let encoded = 0, numbers = 0;
      try {
        JSON.stringify = function(value, ...args) {
          if (typeof value === 'number') numbers++;
          if (Array.isArray(value) && value.length === 1 && Array.isArray(value[0]) && value[0][0] === 0) encoded++;
          return stringify(value, ...args);
        };
        node('pick-3').click();
        const kept = rows().every((row,i) => row === initial[i]);
        const after = keys();
        node('deliver').click();
        const clean = [encoded, numbers];
        JSON.stringify([[0,'3:0']]);
        JSON.stringify(3);
        return {clean, seeded: [encoded, numbers], original, after, kept, shifted: keys()};
      } finally {
        JSON.stringify = stringify;
      }
    })()`);
    const expected = ['-1.25:0', '0:0', '3:0', '3:1', '5:0'].map(key => JSON.stringify([[0,key]]));
    const shifted = ['-2.25:0', '-1:0', '2:0', '2:1', '4:0'].map(key => JSON.stringify([[0,key]]));
    expect(result).toEqual({clean: [0, 0], seeded: [1, 1], original: expected, after: expected, kept: true, shifted});
    return result;
  }, {transform: source => source.replace('range(200)', '[-1.25, 0, 3, 3, 5]')});
}, 30000);

test('inbox load reuses the list index across changes of selection', async () => {
  for (const size of [8, 128]) {
    await suite.run('pressure', async ({evaluate}) => {
      const result = await evaluate(`(() => {
        const add = Set.prototype.add, stringify = JSON.stringify;
        let bindings = 0, encoded = 0;
        try {
          Set.prototype.add = function(key) {
            if (typeof key === 'string' && key.startsWith('b|binding:each:')) bindings++;
            return add.call(this, key);
          };
          JSON.stringify = function(value, ...args) {
            if (typeof value === 'number') encoded++;
            return stringify(value, ...args);
          };
          node('pick-5').click();
          node('pick-3').click();
          const clean = [bindings, encoded];
          new Set().add('b|binding:each:0|extra');
          JSON.stringify(6);
          return {clean, seeded: [bindings, encoded], picked: text('current')};
        } finally {
          Set.prototype.add = add;
          JSON.stringify = stringify;
        }
      })()`);
      expect(result).toEqual({clean: [0, 0], seeded: [1, 1], picked: '3'});
      return result;
    }, {transform: source => source.replace('range(200)', 'range(' + size + ')')});
  }
}, 30000);

test('inbox load releases the row listeners on retirement and keeps them across a persisted pagehide', async () => {
  for (const retire of ['pagehide', 'exact-retire']) {
    await suite.run('pressure', async ({call, evaluate}) => {
      const listeners = async () => (await call('Runtime.evaluate', {
        includeCommandLineAPI: true, returnByValue: true,
        expression: `[getEventListeners(window).pagehide?.length ?? 0,
          getEventListeners(document.body)['exact-retire']?.length ?? 0]`,
      })).result.value;
      const [hide, unmount] = await listeners();
      const result = await evaluate(`(() => {
        const receive = node('deliver');
        dispatchEvent(new PageTransitionEvent('pagehide', {persisted: true}));
        dispatchEvent(new PageTransitionEvent('pageshow', {persisted: true}));
        receive.click();
        const restored = text('unread');
        const close = () => ${retire === 'pagehide'
          ? "dispatchEvent(new PageTransitionEvent('pagehide'))"
          : "document.body.dispatchEvent(new Event('exact-retire'))"};
        close();
        close();
        receive.click();
        return {restored, retired: text('unread'), failures: errors.slice()};
      })()`);
      expect(result).toEqual({restored: '101', retired: '101', failures: []});
      expect(await listeners()).toEqual([hide - 1, unmount - 1]);
      return result;
    }, {api: respond});
  }
}, 30000);

const measuredConversation = {
  api: respond,
  transform: source => source.replace('list flex=1', 'list virtualized=true estimated-item-height=136 flex=1'),
};

test('inbox load follows an End key through new measurements on the focused list', async () => {
  await suite.run('pressure', async ({call, click, evaluate, frame, size, wait}) => {
    await size(375, 720);
    await click('open');
    await frame();
    await frame();
    await evaluate(`{
      const list = node('conversation');
      list.tabIndex = 0;
      list.focus();
      list.addEventListener('scrollend', () => { window.arrived = true; });
    }`);
    const press = async (key, windowsVirtualKeyCode, prevent = false) => {
      await evaluate('window.arrived = false');
      if (prevent) await evaluate("document.addEventListener('keydown', e => e.preventDefault(), {once: true})");
      for (const type of ['rawKeyDown', 'keyUp']) {
        await call('Input.dispatchKeyEvent', {type, key, code: key, windowsVirtualKeyCode});
      }
      if (prevent) await evaluate("node('conversation').scrollTop = 950");
      await wait('window.arrived');
      await frame();
      await frame();
    };
    await press('End', 35);
    const result = await evaluate(`(() => {
      const list = node('conversation');
      return {
        focused: list === document.activeElement,
        gap: list.scrollHeight - list.scrollTop - list.clientHeight,
        message: node('message-79')?.firstElementChild.textContent,
      };
    })()`);
    expect(result).toEqual({focused: true, gap: 0, message: 'Reply 79 to thread 0'});
    await press('Home', 36);
    expect(await evaluate("node('conversation').scrollTop")).toBe(0);
    await press('End', 35, true);
    expect(await evaluate("node('conversation').scrollTop"), 'a canceled key cannot claim a later scroll').toBe(950);
    return result;
  }, measuredConversation);
}, 30000);

test('inbox load reaches the measured end of a narrow conversation in one jump', async () => {
  for (const intent of ['end', 'near', 'retreat']) {
    await suite.run('pressure', async ({click, evaluate, frame, size}) => {
      await size(375, 720);
      await click('open');
      await frame();
      await frame();
      await evaluate(`{
        const list = node('conversation');
        const intent = '${intent}';
        window.leading = () => {
          const top = list.getBoundingClientRect().top;
          for (const row of list.querySelectorAll('[data-testid^=message-]')) {
            const rect = row.getBoundingClientRect();
            if (rect.top <= top && rect.bottom > top) return [row.dataset.testid, top - rect.top];
          }
        };
        if (intent === 'retreat') {
          // Retreat between the first measured placement and the frame that extends the rail.
          const observer = new MutationObserver(records => {
            if (!records.some(r => r.target === node('message-79')?.parentElement)) return;
            observer.disconnect();
            list.scrollTop -= 160;
            window.stopped = leading();
          });
          observer.observe(list, {attributes: true, attributeFilter: ['style'], subtree: true});
        }
        list.scrollTop = list.scrollHeight - list.clientHeight - (intent === 'near' ? 160 : 0);
      }`);
      await frame();
      await frame();
      const result = await evaluate(`(() => {
        const list = node('conversation'), last = node('message-79');
        return {
          count: list.querySelectorAll('[data-testid^=message-]').length,
          leading: leading(), stopped: window.stopped,
          bottom: last && Math.round(last.getBoundingClientRect().bottom -
            (list.getBoundingClientRect().top + list.clientTop + list.clientHeight)),
          gap: list.scrollHeight - list.scrollTop - list.clientHeight,
        };
      })()`);
      expect(result.count).toBeLessThan(16);
      expect(result.leading).toBeDefined();
      if (intent === 'end') {
        expect(result.bottom, 'the last message meets the bottom of the list').toBe(0);
        expect(result.gap, 'one jump exposes the last message').toBe(0);
      }
      if (intent === 'near') expect(result.gap, 'a short stop stays short').toBeGreaterThanOrEqual(160);
      if (intent === 'retreat') expect(result.leading, 'new input cancels the correction').toEqual(result.stopped);
      return {intent, ...result};
    }, measuredConversation);
  }
}, 30000);

test('inbox load shares the fixed conversation index and builds one row per opening', async () => {
  for (const size of [8, 128]) {
    await suite.run('pressure', async ({evaluate}) => {
      const result = await evaluate(`(() => {
        const size = ${size};
        const list = () => Array.from(node('conversation').children);
        const check = thread => {
          const messages = list();
          const keys = Array.from(node('conversation').querySelectorAll('[data-k]'), el => el.dataset.k);
          return new Set(keys).size === size * 5 && messages.length === size && messages.every((el, i) => {
            const image = el.lastElementChild;
            return el === node('message-' + i) && el.firstElementChild.textContent === 'Reply ' + i + ' to thread ' + thread &&
              image.tagName === 'IMG' && image.alt === 'Visit timeline' && image.getAttribute('src') === '/note?timeline';
          });
        };
        const click = id => node(id).click();
        const open = () => {
          let entries = 0, created = 0, retained = 0, flattened = 0;
          const set = Map.prototype.set, create = Document.prototype.createElement;
          const add = Set.prototype.add, flatMap = Array.prototype.flatMap;
          const rowKey = key => typeof key === 'string' && key.startsWith('n') && key.includes('[[');
          try {
            Set.prototype.add = function(key) {
              if (rowKey(key)) retained++;
              return add.call(this, key);
            };
            Array.prototype.flatMap = function(...args) {
              if (rowKey(this[0]?.key)) flattened++;
              return flatMap.apply(this, args);
            };
            Map.prototype.set = function(key, value) {
              if (typeof key === 'string' && key.includes('|[[')) entries++;
              return set.call(this, key, value);
            };
            Document.prototype.createElement = function(...args) {
              created++;
              return create.apply(this, args);
            };
            click('open');
            const clean = [entries, created, retained, flattened];
            new Map().set('n0|[[1,"1:0"]]', {});
            new Set().add('n0[[1,"1:0"]]');
            [{key: 'n0[[1,"1:0"]]'}].flatMap(item => [item]);
            document.createElement('div');
            return [clean, [entries, created, retained, flattened]];
          } finally {
            Set.prototype.add = add;
            Array.prototype.flatMap = flatMap;
            Map.prototype.set = set;
            Document.prototype.createElement = create;
          }
        };
        const first = open(), before = list(), initial = check(0);
        click('pick-4');
        const changed = check(4) && list().every((el, i) => el === before[i]);
        click('open');
        click('pick-2');
        const second = open(), again = check(2) && before.every(el => !el.isConnected);
        return {first, second, initial, changed, again};
      })()`);
      const work = [[0, 6, 0, 0], [1, 7, 1, 1]];
      expect(result).toEqual({first: work, second: work, initial: true, changed: true, again: true});
      return result;
    }, {api: respond, transform: source => source.replace('range(80)', 'range(' + size + ')')});
  }
}, 30000);

test('inbox load tracks rows without copying empty instance state', async () => {
  for (const size of [8, 128]) {
    await suite.run('pressure', async ({evaluate, call, wait}) => {
      await evaluate(`{
        window.copies = 0;
        window.originalCopy = structuredClone;
        window.structuredClone = (...args) => { copies++; return originalCopy(...args); };
        node('pick-4').click();
        node('open').click();
        node('open').click();
        node('search').focus();
      }`);
      await call('Input.insertText', {text: '2'});
      await wait("text('remote') === '2' && !node('pick-4')");
      await evaluate("node('search').select()");
      await call('Input.insertText', {text: ''});
      await wait("text('remote') === '' && !!node('pick-4')");
      const result = await evaluate(`(() => {
        node('deliver').click();
        node('pick-3').click();
        const actual = copies;
        structuredClone(new Map());
        window.structuredClone = originalCopy;
        return [actual, copies, text('current'), text('count'), text('pick--1'), document.activeElement === node('search')];
      })()`);
      expect(result).toEqual([0, 1, '3', String(size), 'Thread -1', true]);
      return result;
    }, {api: respond, transform: source => source.replace('range(200)', 'range(' + size + ')')});
  }
}, 30000);

test('inbox load visits only affected keys when the same items change selection', async () => {
  for (const count of [8, 128]) {
    await suite.run('pressure', async ({evaluate}) => {
      const result = await evaluate(`(() => {
        const rows = Array.from(node('rows').querySelectorAll('[data-testid^="row-"]'));
        const kept = rows.at(-1)._row;
        const key = kept.key;
        const map = Array.prototype.map;
        const click = Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'onclick');
        let keys = 0, visits = 0, writes = 0;
        try {
          Object.defineProperty(kept, 'key', {configurable:true, get(){ keys++; return key; }});
          Array.prototype.map = function(fn, receiver) {
            if (this.length === rows.length && this[0] === 0) visits += this.length;
            return map.call(this, fn, receiver);
          };
          Object.defineProperty(HTMLElement.prototype, 'onclick', {...click, set(value) {
            if (click.get.call(this) === value) writes++;
            click.set.call(this, value);
          }});
          node('pick-3').click();
          node('expand-4').click();
          node('pick-5').click();
          const clean = [keys, visits, writes];
          const button = node('pick-5');
          button.onclick = button.onclick;
          void kept.key;
          Array.from({length:rows.length}, (_,i) => i).map(i => i);
          return {clean, seeded: [keys, visits, writes], current:text('current'), height:node('row-4').offsetHeight};
        } finally {
          Object.defineProperty(kept, 'key', {configurable:true, writable:true, value:key});
          Array.prototype.map = map;
          Object.defineProperty(HTMLElement.prototype, 'onclick', click);
        }
      })()`);
      expect(result).toEqual({clean: [0, 0, 0], seeded: [1, count, 1], current:'5', height:64});
      return result;
    }, {api:respond, transform: source => source.replace('range(200)', 'range(' + count + ')')});
  }
}, 30000);

test('inbox load keeps the slot maps and skips sibling walks when keys stay ordered', async () => {
  for (const size of [8, 128]) {
    await suite.run('pressure', async ({evaluate}) => {
      const result = await evaluate(`(() => {
        node('pick-1').click();
        const first = node('row-0'), pick = node('pick-3');
        const parents = [node('mail'), node('panes'), node('rows'), node('current').parentNode, node('row-1')];
        const indexes = parents.map(el => el._slots);
        const next = Object.getOwnPropertyDescriptor(Node.prototype, 'nextSibling').get;
        let walks = 0;
        const sampled = [...parents, first, node('row-1'), node('start'), node('current'), node('folders')];
        const changed = () => parents.filter((el,i) => el._slots !== indexes[i]).length;
        for (const el of new Set(sampled)) {
          Object.defineProperty(el, 'nextSibling', {configurable: true, get() {
            walks++;
            return next.call(this);
          }});
        }
        try {
          pick.focus();
          pick.click();
          node('expand-1').click();
          const clean = [changed(), walks];
          parents[0]._slots = new Map(indexes[0]);
          void first.nextSibling;
          const seeded = [changed(), walks];
          parents[0]._slots = indexes[0];
          node('deliver').click();
          node('open').click();
          const opened = !!node('message-1');
          node('open').click();
          return {
            ready: indexes.every(map => map instanceof Map), clean, seeded,
            kept: pick.isConnected && document.activeElement === pick,
            active: text('current'), height: node('row-1').offsetHeight,
            head: node('rows').firstElementChild.dataset.testid, opened, closed: !node('message-1'),
          };
        } finally {
          for (const el of sampled) delete el.nextSibling;
        }
      })()`);
      expect(result).toEqual({
        ready: true, clean: [0, 0], seeded: [1, 1], kept: true,
        active: '3', height: 64, head: 'row--1', opened: true, closed: true,
      });
      return result;
    }, {api: respond, transform: source => source.replace('range(200)', 'range(' + size + ')')});
  }
}, 30000);

test('inbox load changes one end of a list without visiting retained siblings', async () => {
  for (const size of [8, 128]) {
    await suite.run('pressure', async ({evaluate}) => {
      const result = await evaluate(`(() => {
        node('pick-3').click();
        const list = node('rows');
        const rows = () => Array.from(list.querySelectorAll('[data-testid^=row-]'));
        const before = rows();
        const picked = node('pick-3');
        picked.focus();
        const get = Object.getOwnPropertyDescriptor(Node.prototype, 'nextSibling').get;
        let visits = 0;
        for (const row of before.slice(0,-1)) {
          Object.defineProperty(row, 'nextSibling', {configurable: true, get() {
            visits++;
            return get.call(this);
          }});
        }
        try {
          node('deliver').click();
          const clean = visits;
          void before[1].nextSibling;
          const seeded = visits;
          const after = rows();
          node('expand-3').click();
          const kept = after.slice(1).every((row,i) => row === before[i]);
          const focused = document.activeElement === picked;
          before.at(-1).querySelector('button').click();
          const active = text('current');
          const height = node('row-3').offsetHeight;
          node('pick--1').click();
          return {
            clean, seeded, kept, focused, removed: !before.at(-1).isConnected, active,
            count: after.length, height, first: after[0].dataset.testid, picked: text('current'),
          };
        } finally {
          for (const row of before) delete row.nextSibling;
        }
      })()`);
      expect(result).toEqual({
        clean: 0, seeded: 1, kept: true, focused: true, removed: true, active: '3',
        count: size, height: 64, first: 'row--1', picked: '-1',
      });
      return result;
    }, {transform: source => source.replace('range(200)', 'range(' + size + ')')});
  }
}, 30000);

test('inbox load keeps both ends, moved keys and duplicate occurrences distinct', async () => {
  await suite.run('pressure', async ({evaluate}) => {
    const result = await evaluate(`(() => {
      const rows = () => Array.from(node('rows').querySelectorAll('[data-testid^=row-]'));
      const add = () => {
        node('deliver').click();
        return rows();
      };
      node('pick-2').click();
      const [one, two, other, three] = rows();
      const [a, b, c, d] = add();
      const [e, f, g, h] = add();
      const [i, j, k, l] = add();
      const extended = add();
      const trimmed = add();
      const same = (actual, expected) => actual.length === expected.length &&
        actual.every((row,n) => row === expected[n]);
      const moved = same([a,b,c,d], [two, other, three, one]);
      const shifted = same([e,f,g], [two, other, three]) && h.dataset.testid === 'row-4';
      const returned = same([j,k,l], [two, other, three]) && i !== one;
      const expanded = same(extended.slice(0,4), [i,j,k,l]) && extended.length === 6;
      const closed = same(trimmed, [i,j,k,l]) && !extended[4].isConnected && !extended[5].isConnected;
      const forward = add();
      const ended = same(forward.slice(0, 3), [j,k,l]) && forward[3].dataset.testid === 'row-6';
      const seeded = same([a,b,c,d], [other, two, three, one]);
      const selected = [two,other].every(el => el.style.backgroundColor === 'rgb(199, 227, 252)');
      return {moved, shifted, returned, expanded, closed, ended, seeded, selected};
    })()`);
    expect(result).toEqual({
      moved: true, shifted: true, returned: true, expanded: true, closed: true, ended: true, seeded: false, selected: true,
    });
    return result;
  }, {transform(source) {
    return source.replace('range(200).map(i => i - delivered)',
      'delivered == 1 ? [2, 2, 3, 1] : delivered == 2 ? [2, 2, 3, 4] : ' +
      'delivered == 4 ? [1, 2, 2, 3, 4, 5] : delivered == 6 ? [2, 2, 3, 6] : [1, 2, 2, 3]');
  }});
}, 30000);
