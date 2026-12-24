import {expect, test} from 'bun:test';
import {readFileSync} from 'node:fs';

export function registerCompositionEnd({browserEngines, compose, drive, engineBrowser, field, fixture, mode, publications, publish, removable, text}) {
  test(`4 ${mode} compositionend delivers the settled word once in either input order`, async () => {
    for (const tag of ['input', 'textarea']) {
      const source = fixture('controlled', tag === 'input' ? 'none' : 'select')
        .replace('  action edit', `  action finish(v: string, e: CompositionEvent):
    seen = seen + "[" + v + "|" + e.data + "]"
  action edit`)
        .replace('input value=draft input=edit', `${tag} value=draft input=edit compositionend=finish`);
      const publication = publish('finish-' + tag, mode, source);
      for (const engine of browserEngines) await drive(engineBrowser(engine), publication, async page => {
        const result = await field(page).evaluate(n => {
          n.focus();
          const event = (type, data) => n.dispatchEvent(new CompositionEvent(type, {bubbles:true, data}));
          const edit = (data, isComposing) => {
            n.value = 'A' + data;
            n.dispatchEvent(new InputEvent('input', {bubbles:true, data, isComposing}));
          };
          const snapshots = [];
          for (const [word, trailing] of [['かな', true], ['仮名', false], ['', true]]) {
            event('compositionstart', '');
            edit('か', true);
            edit('かな', true);
            n.value = 'A' + word;
            if (!trailing) edit(word, false);
            event('compositionend', word);
            if (trailing) edit(word, false);
            event('compositionend', word);
            const read = id => document.querySelector('[data-testid=' + id + ']').textContent;
            snapshots.push([read('draft'), read('reads'), read('seen')]);
          }
          return snapshots;
        });
        expect(result, engine).toEqual([
          ['Aかな', '2', 'none[Aかな|かな]'],
          ['A仮名', '5', 'none[Aかな|かな][A仮名|仮名]'],
          ['A', '8', 'none[Aかな|かな][A仮名|仮名][A|]'],
        ]);
      });
    }
  }, 30000);
  test(`4 ${mode} compositionend alone sees the commit before a held write`, async () => {
    const only = fixture('controlled', 'none')
      .replace('input=edit', 'compositionend=edit')
      .replace('    draft = v', '    seen = v');
    const publication = publish('finish-only', mode, only);
    await drive(engineBrowser('chromium'), publication, async page => {
      expect(await field(page).isEditable()).toBe(true);
      await field(page).selectText();
      const cdp = await page.context().newCDPSession(page);
      await compose(cdp, 'かな');
      await page.getByTestId('write').evaluate(b => b.click());
      expect(await field(page).inputValue()).toBe('かな');
      await cdp.send('Input.insertText', {text:'かな'});
      expect([await text(page, 'seen'), await text(page, 'reads'), await field(page).inputValue()])
        .toEqual(['かな', '1', 'D']);
    });
    expect(publication.needs['index.html'].control_sources.find(s => s.test_id === 'field').parts)
      .toContain('composition');
  });
  for (const reader of ['', 'input', 'change']) test(`4 ${mode} compositionend with ${reader || 'no'} reader preserves the caret`, async () => {
    const source = fixture('controlled', 'none')
      .replace('input=edit', (reader ? reader + '=observe ' : '') + 'compositionend=edit');
    const publication = publish('accept-' + reader, mode, source);
    for (const engine of browserEngines) await drive(engineBrowser(engine), publication, async page => {
      const result = await field(page).evaluate((n, reader) => {
        n.focus();
        n.dispatchEvent(new CompositionEvent('compositionstart'));
        n.value = 'かな';
        n.setSelectionRange(1, 1);
        document.querySelector('[data-testid=write]').click();
        const writes = [];
        const replace = n.setRangeText.bind(n);
        n.setRangeText = (...args) => { writes.push(args[0]); replace(...args); };
        if (reader) n.dispatchEvent(new InputEvent('input', {bubbles:true}));
        const before = n.value;
        n.dispatchEvent(new CompositionEvent('compositionend', {data:'かな'}));
        const after = [n.value, n.selectionStart];
        if (reader === 'change') n.dispatchEvent(new Event('change', {bubbles:true}));
        return [writes, before, ...after];
      }, reader);
      expect(result, engine).toEqual([[], 'かな', 'かな', 1]);
      expect([await text(page, 'draft'), await text(page, 'changes'), await text(page, 'reads')])
        .toEqual(['かな', reader ? 'かな' : 'none', '1']);
    });
  });
  test(`4 ${mode} a missing compositionend releases the rejected input`, async () => {
    const source = fixture('controlled', 'none').replace('input=edit', 'input=observe compositionend=edit');
    await drive(engineBrowser('chromium'), publish('missing-end', mode, source), async page => {
      await field(page).evaluate(async n => {
        n.dispatchEvent(new CompositionEvent('compositionstart'));
        n.value = 'かな';
        n.dispatchEvent(new InputEvent('input', {bubbles:true}));
        await new Promise(resolve => setTimeout(resolve, 0));
        n.dispatchEvent(new CompositionEvent('compositionend', {data:'かな'}));
      });
      expect([await field(page).inputValue(), await text(page, 'changes'), await text(page, 'reads')])
        .toEqual(['A', 'かな', '0']);
    });
  });
  test(`4 ${mode} readonly fields omit compositionend editor hooks`, async () => {
    const source = fixture('controlled', 'none').replace('input=edit', 'readonly=true compositionend=edit');
    const page = publish('readonly-end', mode, source);
    expect(page.needs['index.html'].union).not.toContain('composition');
    expect(readFileSync(publications.get(new URL(page.url).pathname), 'utf8')).not.toContain('function controlEditor(');
  });
  test(`4 ${mode} compositionend releases a removed input`, async () => {
    const source = removable()
      .replace('    reads = reads + 1', '  action finish(v: string):\n    reads = reads + 1')
      .replace('input=edit', 'input=edit compositionend=finish')
      .replace('press=act', 'focus=act');
    await drive(engineBrowser('chromium'), publish('drop-end', mode, source), async page => {
      const result = await field(page).evaluate(n => {
        n.dispatchEvent(new CompositionEvent('compositionstart'));
        const started = !!n._composition;
        document.querySelector('[data-testid=act]').focus();
        return [started, n.isConnected, !!n._composition];
      });
      expect(result).toEqual([true, false, false]);
    });
  });
  test(`4 ${mode} compositionend after an interrupted edit cannot use the old draft`, async () => {
    const source = fixture('controlled', 'none').replace('input=edit', 'compositionend=edit');
    await drive(engineBrowser('chromium'), publish('interrupted', mode, source), async page => {
      await field(page).evaluate(n => {
        n.focus();
        n.dispatchEvent(new CompositionEvent('compositionstart'));
        n.value = 'かな';
        n.blur();
        n.focus();
        n.value = '仮名';
        n.dispatchEvent(new CompositionEvent('compositionend', {data:'かな'}));
      });
      expect([await text(page, 'reads'), await field(page).inputValue()]).toEqual(['0', '仮名']);
    });
  });
}
