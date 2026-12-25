import { test, expect } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

export function registerTileReorder(build, visit, cli) {
  test('a pan keeps the percentage offset at recognition and adds the drag in pixels', async () => {
    const {result,out} = build('relative-pan',`component App:
  view:
    box testId="card" width=200 height=100 translate="10% -5%" gesture="pan"
`,false);
    expect(result.exitCode,result.stdout.toString()).toBe(0);
    await visit(readFileSync(join(out,'index.html'),'utf8'), async (page,url) => {
      await page.goto(url.href);
      const card = page.getByTestId('card');
      await page.waitForFunction(()=>document.querySelector('[data-testid=card]').style.touchAction);
      const start = await card.boundingBox();
      expect(start).toEqual({x:20,y:-5,width:200,height:100});
      await card.hover();
      await page.mouse.down();
      await page.mouse.move(140,45);
      expect(await card.boundingBox()).toEqual(start);
      await page.mouse.move(160,55);
      expect(await card.boundingBox()).toEqual({...start,x:40,y:5});
      await page.mouse.up();
    }, path => path!=='/' ? new Response(Bun.file(join(out,path))) : undefined);
  },60000);

  for (const dev of [false, true]) {
    test(`a windowed listbox reorders rows after a scroll (dev=${dev})`, async () => {
      const source = `component App:
  state result = ""
  action drop(item: string, before: string?):
    result = item + "/" + (match before { case some(other) => other, case none => "end" })
  view:
    column:
      list id="pins" role="listbox" aria-label="Pins" virtualized=true reorderdrop=drop height=200 estimated-item-height=40:
        for id in range(60).map(i => \`row-\${i}\`) key=id:
          row role="option" height=40:
            column reorderFor="pins" touch-action="none" testId=id width=32:
              text id
      text result testId="result"
`;
      const {result,out} = build(`listbox-order-${dev}`,source,dev);
      expect(result.exitCode,result.stdout.toString()).toBe(0);
      await visit(readFileSync(join(out,'index.html'),'utf8'), async (page,url) => {
        await page.goto(url.href);
        await page.locator('[data-reorderfor][tabindex="0"]').first().waitFor();
        const drag = async (from, to, y) => {
          await page.getByTestId(from).hover();
          const target = await page.getByTestId(to).boundingBox();
          await page.mouse.down();
          await page.mouse.move(target.x+4, target.y+y, {steps:12});
          await page.mouse.up();
        };
        const scroll = top => page.locator('#pins').evaluate((list,y) => list.scrollTop = y, top);
        await scroll(30 * 40);
        await drag('row-33','row-31',2);
        await page.getByText('row-33/row-31',{exact:true}).waitFor();
        // Only a mounted row whose index is the last one accepts a drop at the end.
        await scroll(60 * 40);
        await drag('row-57','row-59',38);
        await page.getByText('row-57/end',{exact:true}).waitFor();
      }, path => /^\/(motion|exact-motion)\.[0-9a-f]{12}\.(wasm|mjs)$/.test(path) ? new Response(Bun.file(join(out,path))) : undefined);
    }, 60000);
    test(`mounted tiles preview row crossings and drop by key (dev=${dev})`, async () => {
      const layout = dev ? 'virtualized=false display="grid" grid-template-columns="100px 100px 100px"' :
        'display="flex" flex-direction="row" flex-wrap="wrap"';
      const source = `component App:
  state tiles = ["a", "b", "c", "d", "e"${dev ? '' : ', "f"'}]
  state drops = ""
  action move(item: string, before: string?):
    let rest = tiles.filter(k => k != item)
    let i = match before { case some(b) => rest.indexOf(b), case none => rest.length }
    tiles = rest.slice(0, i).concat([item]).concat(rest.slice(i, rest.length))
    drops = drops + item + "/" + (match before { case some(b) => b, case none => "end" }) + ","
  view:
    column:
      list id="tiles" width=316 ${layout} gap=8 reorderdrop=move:
        for tile in tiles key=tile:
          column width=100 height=100 testId=tile:
            button "Move" reorderFor="tiles" touch-action="none" aria-label=tile
      text drops testId="drops"
`;
      const {result,out} = build(`tile-order-${dev}`,source,dev);
      expect(result.exitCode, result.stdout.toString() + result.stderr.toString()).toBe(0);
      if (!dev) {
        const embed = join(out,'..','embed');
        const built = Bun.spawnSync([cli,'--static-web','build',join(out,'..'),'--embed','--out',embed]);
        expect(built.exitCode, built.stdout.toString()).toBe(0);
        const host = '<div id="host"></div><script type="module">import {mount} from "/index.js"; mount(document.getElementById("host"))</script>';
        await visit(host, async (page,url) => {
          await page.goto(url.href);
          await page.locator('#tiles').evaluate(el=>Object.assign(el.style,{height:'128px',overflow:'auto'}));
          await page.getByTestId('b').locator('[tabindex="0"]').hover();
          await page.mouse.down();
          await page.mouse.move(130,56);
          await page.mouse.wheel(0,80);
          await page.waitForFunction(el=>el.getBoundingClientRect().y<0, await page.getByTestId('d').elementHandle(), {timeout:3000});
          await page.mouse.up();
        }, path=>path!=='/' ? new Response(Bun.file(join(embed,path))) : undefined);
      }
      await visit(readFileSync(join(out,'index.html'),'utf8'), async (page,url) => {
        await page.goto(url.href);
        const tile = name => page.getByTestId(name);
        const grip = tile('b').getByRole('button');
        await tile('b').locator('[data-reorderfor][tabindex="0"]').waitFor();
        const origin = await tile('b').boundingBox();
        const at = (name, dx, dy) => page.waitForFunction(({name,x,y}) => {
          const box = document.querySelector('[data-testid="'+name+'"]').getBoundingClientRect();
          return Math.abs(box.x-x)<0.5 && Math.abs(box.y-y)<0.5;
        }, {name,x:origin.x+dx,y:origin.y+dy}, {timeout:3000});
        const start = await grip.boundingBox();
        const move = (dx,dy) => page.mouse.move(start.x+5+dx,start.y+5+dy);
        await move(0,0);
        await page.mouse.down();
        await move(108,0);
        await at('c',0,0);
        await page.keyboard.press('Escape');
        await page.mouse.up();
        await at('c',108,0);
        expect(await tile('drops').textContent()).toBe('');
        await move(0,0);
        await page.mouse.down();
        await move(108,0);
        await at('c',0,0);
        await move(48,0);
        await at('c',108,0);
        await page.mouse.up();
        expect(await tile('drops').textContent()).toBe('');
        await move(0,0);
        await page.mouse.down();
        await move(-108,108);
        await at('d',108,0);
        await at('c',0,0);
        await at('e',0,108);
        expect(await tile('drops').textContent()).toBe('');
        await page.mouse.up();
        await at('b',-108,108);
        expect(await tile('drops').textContent()).toBe('b/e,');
        await grip.press('Space');
        await page.keyboard.press('ArrowUp');
        await at('b',-108,0);
        await page.keyboard.press('ArrowDown');
        await page.keyboard.press('ArrowRight');
        if (!dev) await page.keyboard.press('ArrowRight');
        await at('b',dev ? 0 : 108,108);
        await page.keyboard.press('Enter');
        expect(await tile('drops').textContent()).toBe('b/e,b/end,');
        // The release can be the first contact reported over the final slot.
        await page.emulateMedia({reducedMotion:'reduce'});
        const input = await page.context().newCDPSession(page);
        const mouse = (type,dx,dy) => input.send('Input.dispatchMouseEvent',{
          type, button:'left', buttons:type==='mouseReleased'?0:1, clickCount:1,
          x:start.x+5+dx, y:start.y+5+dy,
        });
        await mouse('mousePressed',dev ? 0 : 108,108);
        await mouse('mouseMoved',-108,108);
        await at('b',-108,108);
        await mouse('mouseReleased',-108,0);
        await at('b',-108,0);
        expect(await tile('drops').textContent()).toBe('b/e,b/end,b/a,');

        // A fast drag may cross slop only on release.
        await mouse('mousePressed',-108,0);
        await mouse('mouseReleased',-101,0);
        expect(await tile('drops').textContent()).toBe('b/e,b/end,b/a,');
        await mouse('mousePressed',-108,0);
        await mouse('mouseReleased',0,0);
        expect(await tile('drops').textContent()).toBe('b/e,b/end,b/a,b/c,');
        // At 125% zoom a 126px viewport rounds to 158px, leaving 102px to scroll.
        const rail = await page.addStyleTag({content:`#tiles{height:${dev ? 126 : 128}px;overflow:auto;zoom:1.25}`});
        await mouse('mousePressed',27,0);
        await mouse('mouseMoved',27,140);
        await at('d',162,dev ? -102 : -100);
        await at('b',27,140);
        // Once the last scroll event has landed, holding the edge needs no new boxes.
        expect(await tile('b').evaluate(async el => {
          await new Promise(requestAnimationFrame);
          let reads = 0;
          el.getBoundingClientRect = () => {
            reads++;
            return Element.prototype.getBoundingClientRect.call(el);
          };
          await new Promise(requestAnimationFrame);
          delete el.getBoundingClientRect;
          return reads;
        })).toBe(0);
        await page.keyboard.press('Escape');
        await mouse('mouseReleased',27,140);
        await rail.evaluate(node=>node.remove());

        await page.addStyleTag({content:'body{min-height:200vh}'});
        await mouse('mousePressed',0,0);
        await mouse('mouseMoved',0,32);
        await page.evaluate(() => scrollBy(0,80));
        await at('b',0,32);
        await at('d',108,-80);
        await page.keyboard.press('Escape');
        await mouse('mouseReleased',0,32);
        await page.evaluate(() => scrollTo(0,0));

        // Distributing one spare pixel makes the centre tile slightly wider.
        await page.addStyleTag({content:`
          #tiles{width:317px}
          #tiles > *{flex-grow:1}
          [data-testid=b]{margin-top:.1px}
        `});
        await grip.press('Space');
        await page.keyboard.press('ArrowRight');
        await page.keyboard.press('Enter');
        expect(await tile('drops').textContent()).toEndWith('b/d,');
        await mouse('mousePressed',108,0);
        await mouse('mouseMoved',0,0);
        await mouse('mouseReleased',0,0);
        expect(await tile('drops').textContent()).toEndWith('b/d,b/c,');
      }, path => /^\/(motion|exact-motion)\.[0-9a-f]{12}\.(wasm|mjs)$/.test(path) ? new Response(Bun.file(join(out,path))) : undefined);
    });
  }
}
