import {expect, test} from 'bun:test';
import {mkdtempSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {webPublisher} from './support/browser.mjs';

const cli=webPublisher(process.env.EXACT_WEB_PUBLISHER);
const source=`component App:
  state found = ""
  state count = 0
  action inspect(e: PointerEvent):
    found = \`\${e.characterRange?.start ?? -1},\${e.characterRange?.end ?? -1}\`
    count = count + 1
  view:
    column width=600 padding=20 font-size=20:
      text "🍵生の声を生かす" contextmenu=inspect testId="plain"
      text "🍵生の声を生かす" contextmenu=inspect testId="narrow" width=105
      text "👨‍👩‍👧x and" contextmenu=inspect testId="family"
      text contextmenu=inspect testId="runs":
        text "Hi "
        text "生き" font-weight=700
        text " end"
      text "one two" contextmenu=inspect testId="tall" line-height=3
      text "מים חיים" contextmenu=inspect testId="rtl"
      text "abc מים def" contextmenu=inspect testId="mixed"
      column height=130:
        column scale=2 transform-origin="0 0" height=60:
          text "large" contextmenu=inspect testId="scaled" line-height=3
      text "生の" pointerdown=inspect pointermove=inspect pointerup=inspect testId="pressed"
      column contextmenu=inspect testId="box":
        text "In a box"
      button "Menu" contextmenu=inspect
      text found testId="found"
      text \`\${count}\` testId="count"
`;

const engines=['chromium',...(process.platform==='darwin'?['webkit','firefox']:[])];

test.each(engines)('%s names the character on either half of a glyph',async engine=>{
  const app=mkdtempSync(join(tmpdir(),'exact-characters-')),out=join(app,'site');
  let browser;
  try{
    writeFileSync(join(app,'app.json'),JSON.stringify({name:'Reader',app:{name:'Reader',id:'dev.exact.reader'}}));
    writeFileSync(join(app,'app.contract'),source);
    const built=Bun.spawnSync([cli,'--static-web','build',app,'--out',out,'--json']);
    expect(built.exitCode,built.stdout.toString().slice(0,1200)).toBe(0);
    browser=await suiteBrowser(engine);
    const page=await browser.newPage();
    page.setDefaultTimeout(5000);
    await page.goto('file://'+join(out,'index.html'));
    let count=0;
    const found=async()=>{
      await page.waitForFunction(n=>document.querySelector('[data-testid=count]').textContent===n,`${++count}`);
      return page.getByTestId('found').textContent();
    };
    const click=async(x,y)=>{
      await page.mouse.click(x,y,{button:'right'});
      return found();
    };
    const glyph=(id,start,length)=>page.getByTestId(id).evaluate((node,[start,length])=>{
      const texts=document.createTreeWalker(node,NodeFilter.SHOW_TEXT);
      let text=texts.nextNode();
      while(start>=text.length){start-=text.length;text=texts.nextNode();}
      const range=document.createRange();
      range.setStart(text,start);
      range.setEnd(text,start+length);
      const {left,top,width,height}=range.getBoundingClientRect();
      return {left,top,width,height};
    },[start,length]);
    for(const [id,start,length] of [
      ['plain',0,2],['plain',2,1],['plain',6,1],['narrow',2,1],['narrow',6,1],['family',0,8],
      ['family',8,1],['runs',3,1],['runs',4,1],['runs',5,1],['rtl',0,1],['rtl',4,1],
      ['mixed',2,1],['mixed',4,1],['mixed',6,1],['mixed',8,1],
    ]){
      const {left,top,width,height}=await glyph(id,start,length);
      for(const part of [.25,.75]){
        expect([id,part,await click(left+width*part,top+height/2)]).toEqual([id,part,`${start},${start+length}`]);
      }
    }
    expect((await glyph('narrow',6,1)).top).toBeGreaterThan((await glyph('narrow',2,1)).top);
    const plain=await page.getByTestId('plain').boundingBox();
    expect(await click(plain.x+plain.width-4,plain.y+plain.height/2)).toBe('-1,-1');
    for(const id of ['tall','scaled']){
      const line=await page.getByTestId(id).boundingBox(),first=await glyph(id,0,1);
      for(const y of [line.y+3,line.y+line.height-3])
        expect([id,await click(first.left+first.width/2,y)]).toEqual([id,'0,1']);
    }
    const {left,top,width,height}=await glyph('pressed',1,1);
    await page.mouse.move(left+width*.75,top+height/2);
    expect(await found()).toBe('1,2');
    await page.mouse.down();
    expect(await found()).toBe('1,2');
    await page.mouse.up();
    expect(await found()).toBe('1,2');
    const box=await page.getByTestId('box').boundingBox();
    expect(await click(box.x+5,box.y+box.height/2)).toBe('-1,-1');
    // Playwright opens a menu from the keyboard only in Chromium.
    if(engine==='chromium'){
      await page.getByTestId('plain').evaluate(node=>{node.tabIndex=0;node.focus();});
      await page.keyboard.press('ContextMenu');
      expect(await found()).toBe('-1,-1');
    }
  }finally{
    await browser?.close();
    rmSync(app,{recursive:true,force:true});
  }
},60000);
