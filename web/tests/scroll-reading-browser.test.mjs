import {expect} from 'bun:test';
import {publishedPages} from './support/published-pages.mjs';

const {published} = publishedPages();

published('an action reads and moves what scrolls', 'scroll-reading', `component App:
  state heard = ""
  state read = ""
  state shut = false
  state whole = ""
  action hear(x: number, y: number):
    heard = \`\${x} \${y}\`
  action hearPage(x: number, y: number, e: ScrollEvent):
    heard = \`\${x} \${y}\`
    whole = \`\${e.scrollLeft} \${e.scrollTop} \${e.scrollWidth} \${e.scrollHeight} \${e.clientWidth} \${e.clientHeight}\`
  action look(id: string):
    read = (match scrollMetrics(id) { case some(m) => \`\${m.scrollLeft} \${m.scrollTop} \${m.scrollWidth} \${m.scrollHeight} \${m.clientWidth} \${m.clientHeight}\`, case none => "none" })
  action down:
    scrollBy(0, 200)
  action end:
    scrollBy(0, 99999)
  action shutBox:
    shut = !shut
  view:
    column height="100%":
      scroll document id="page" flex=1 min-height=0 scroll=hearPage:
        row position="sticky" top=0 background-color="Canvas":
          for id in ["page", "box", "rows", "title", "gone"] key=id:
            button \`Read \${id}\` press=look(id)
          button "Down" press=down
          button "End" press=end
          button "Shut" press=shutBox
          Picker(listId="rows", active=300)
          Picker(listId="title", active=1)
          Picker(listId="box", active=30)
        text heard testId="heard"
        text read testId="read" height=20
        text whole testId="whole" height=20
        text "A title" id="title"
        scroll id="box" height=100 scroll=hear display=(shut ? "none" : "block"):
          for i in range(40) key=i:
            text \`Line \${i}\` height=20
        list virtualized=true id="rows" height=200 estimated-item-height=20 scroll=hear:
          for i in range(4000) key=i:
            row height=20 testId="row":
              text \`Row \${i}\`
        for i in range(60) key=i:
          text \`Below \${i}\` height=20

component Picker(listId: string, active: number):
  action reveal:
    scrollIntoView(listId, active, block="nearest")
  view:
    button \`Reveal in \${listId}\` press=reveal
`, '/',
  async (page, mode) => {
    const text = id => page.getByTestId(id).textContent();
    const press = name => page.getByRole('button', {name, exact: true}).evaluate(node => node.click());
    const read = async id => { await press(`Read ${id}`); return await text('read'); };
    const rows = () => page.getByTestId('row').count();
    const scroll = async (id, top) => {
      await page.evaluate(([id, top]) => (id === 'page' ? window : document.getElementById(id)).scrollTo(0, top), [id, top]);
      await page.waitForFunction(top => document.querySelector('[data-testid=heard]').textContent === `0 ${top}`, top);
    };
    const sizes = id => page.evaluate(id => {
      const node = id === 'page' ? document.scrollingElement : document.getElementById(id);
      return ['scrollLeft', 'scrollTop', 'scrollWidth', 'scrollHeight', 'clientWidth', 'clientHeight'].map(name => node[name]).join(' ');
    }, id);
    for (const [id, top] of [['box', 110], ['rows', 120], ['page', 130]]) {
      await scroll(id, top);
      const mounted = await rows();
      expect(await read(id)).toBe(await sizes(id));
      expect(await text('read')).toStartWith(`0 ${top} `);
      expect(await rows()).toBe(mounted);
    }
    expect(await text('whole')).toBe(await sizes('page'));
    expect(Number((await read('rows')).split(' ')[3])).toBe(80000);
    expect(await read('title')).toBe('none');
    expect(await read('gone')).toBe('none');
    await press('Shut');
    expect(await read('box')).toBe('none');
    await press('Shut');

    const box = () => page.locator('#box').evaluate(node => node.scrollTop);
    const kept = await box();
    await press('Down');
    await page.waitForFunction(() => scrollY === 330);
    await press('End');
    await page.waitForFunction(() => Math.abs(scrollY + innerHeight - document.documentElement.scrollHeight) < 1);
    expect(await box()).toBe(kept);

    const warnings = [];
    page.on('console', message => message.type() === 'warning' && warnings.push(message.text()));
    await press('Reveal in rows');
    await page.getByText('Row 300', {exact: true}).waitFor();
    expect(warnings).toEqual([]);
    await press('Reveal in title');
    await press('Reveal in box');
    await page.evaluate(() => new Promise(done => requestAnimationFrame(done)));
    expect(warnings.map(text => text.split('.')[0])).toEqual(
      mode === 'development' ? ['scrollIntoView: title has no row 1', 'scrollIntoView: box has no row 30'] : []);
    expect(await box()).toBe(kept);
  });

published('an app whose only command moves the page keeps the move beside a new page', 'scroll-by', `routes nav:
  feed "/" render=build
  about "/about" render=build
  notfound render=build

component App:
  state heard = ""
  action hear(x: number, y: number):
    heard = \`\${x} \${y}\`
  state ends = 0
  action end:
    ends = ends + 1
  action down:
    scrollBy(0, 200)
  action open:
    nav = go(nav, "/about")
  action jump:
    nav = go(nav, "/about")
    scrollBy(0, 200)
  view:
    view height="100%" navigationKey=\`\${top(nav).id}\`:
      if top(nav).name == "feed":
        scroll document height="100%":
          button "Down" press=down
          button "Open" press=open
          button "Jump" press=jump
          for i in range(100) key=i:
            text \`Feed \${i}\` height=20
      else:
        scroll document height="100%" scroll=hear scrollend=end:
          text \`Ended \${ends}\` height=20
          text heard testId="heard" height=20
          scroll height=100 testId="inner" scroll=hear:
            for i in range(100) key=i:
              text \`Inner \${i}\` height=20
          for i in range(100) key=i:
            text \`About \${i}\` height=20
`, '/',
  async page => {
    const press = name => page.getByRole('button', {name}).evaluate(node => node.click());
    const heard = text => page.waitForFunction(text => document.querySelector('[data-testid=heard]')?.textContent === text, text);
    await press('Down');
    await page.waitForFunction(() => scrollY === 200);
    // A page that opens at its start reports nothing.
    const end = page.evaluate(() => new Promise(done => addEventListener('scrollend', () => scrollY || done())));
    await press('Open');
    await end;
    await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
    expect(await page.getByTestId('heard').textContent()).toBe('');
    await page.getByText('Ended 0', {exact: true}).waitFor();
    await page.goBack();
    await page.waitForFunction(() => scrollY === 200);
    await press('Jump');
    await heard('0 200');
    expect(await page.evaluate(() => scrollY)).toBe(200);
    // A box inside the page reports its own offset only.
    await page.getByTestId('inner').evaluate(node => { node.scrollTop = 40; });
    await heard('0 40');
    // One gesture down and back up ends where it began: the end halfway does not reach the page.
    const scroll = (top, halfway) => page.evaluate(([top, halfway]) => new Promise(done => {
      addEventListener('scrollend', event => {
        if (halfway) event.stopPropagation();
        requestAnimationFrame(() => requestAnimationFrame(done));
      }, {capture: true, once: true});
      scrollTo(0, top);
    }), [top, halfway]);
    const ended = async () => Number((await page.getByText(/^Ended/).textContent()).slice(6));
    await scroll(0);
    const before = await ended();
    await scroll(100, true);
    expect(await ended()).toBe(before);
    await scroll(0);
    expect(await ended()).toBe(before + 1);
    // A page that is not visible hears nothing.
    await page.locator('[data-exact-scroll-document]').evaluate(node => { node.style.visibility = 'hidden'; });
    await scroll(100);
    expect(await ended()).toBe(before + 1);
  });

published('a list that the window scrolls answers with the window', 'scroll-window-list', `component App:
  state read = ""
  action look:
    read = (match scrollMetrics("rows") { case some(m) => \`\${m.scrollLeft} \${m.scrollTop} \${m.scrollWidth} \${m.scrollHeight} \${m.clientWidth} \${m.clientHeight}\`, case none => "none" })
  view:
    view:
      row position="fixed" top=0 left=0 z-index=2:
        button "Read" press=look
        text read testId="read"
      column aria-hidden=true:
        list virtualized=true id="rows" display="block" max-height="none" estimated-item-height=20:
          for i in range(4000) key=i:
            row height=20:
              text \`Row \${i}\`
`, '/',
  async page => {
    await page.evaluate(() => scrollTo(0, 1300));
    await page.getByText('Row 65', {exact: true}).waitFor();
    await page.getByRole('button', {name: 'Read'}).evaluate(node => node.click());
    expect(await page.getByTestId('read').textContent()).toBe(await page.evaluate(() => {
      const node = document.scrollingElement;
      return [node.scrollLeft, 1300, node.scrollWidth, node.scrollHeight, node.clientWidth, node.clientHeight].join(' ');
    }));
  });
