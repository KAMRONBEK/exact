import {expect, test} from 'bun:test';
import {mkdtempSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {staticPublication} from '../serve/static-publication.mjs';
import {webPublisher} from './support/browser.mjs';

const cli=webPublisher(process.env.EXACT_WEB_PUBLISHER);
async function until(predicate,description){
  for(let i=0;i<400;i++){
    if(await predicate())return;
    await Bun.sleep(10);
  }
  throw Error('No '+description);
}

const protocol='graphql-transport-ws';
const protocolHeader=`  header "Sec-WebSocket-Protocol" "${protocol}"\n`;
const socketApp = (origin, header='') => `type Book = { price: number }
source book() -> Book:
  url "${origin}/ws"
${header}source subscribe(method: string, params: string[]) -> bool:
  socket book
  body json
source barrier() -> bool:
  origin serving
  url "/barrier"
  method "POST"
component App:
  state rejected = ""
  mutation joined as shape bool queue
    on failed(e):
      rejected = e.message
  state following = true
  state count = 0
  state opens = 0
  state ends = 0
  resource last = book() when following as shape Book?
  action opened:
    opens = opens + 1
    send joined = subscribe("SUBSCRIBE", ["depth.200ms.SOL_USDC", "trade.SOL_USDC"])
  action ask:
    send joined = subscribe("ASK", [])
  action hold:
    send joined = barrier()
    send joined = subscribe("STALE", [])
  action batch:
    send joined = subscribe("ONE", [])
    send joined = subscribe("TWO", [])
    send joined = subscribe("THREE", [])
  action closed:
    ends = ends + 1
  action record:
    count = count + 1
  action reconnect:
    refresh last
  action toggle:
    if following:
      send joined = subscribe("LEAVE", [])
    following = !following
  view:
    column:
      text count testId="count"
      text (match last { case some(value) => value.price, case none => 0 }) testId="price"
      text opens testId="opens"
      text ends testId="ends"
      text rejected testId="rejected"
      text (match failure(last) { case some(f) => f.message, case none => "ok" }) testId="error"
      text (match failure(joined) { case some(f) => f.message, case none => match joined { case some(value) => value ? "sent" : "false", case none => "ready" } }) testId="result"
      button "Ask" press=ask
      button "Hold" press=hold
      button "Batch" press=batch
      button "Reconnect" press=reconnect
      button "Follow" press=toggle
`;
function socketFiles(root,origin,source,grants=['net.websocket '+origin]){
  writeFileSync(join(root,'app.contract'),source);
  writeFileSync(join(root,'app.json'),JSON.stringify({
    app:{id:'dev.exact.feed',name:'Feed'},grants,
    event_streams:{last:{on_open:'opened',on_event:'record',on_end:'closed',idle_ms:60000}}
  }));
}

test('WebSocket admission checks the origin, request headers and owner',()=>{
  const root=mkdtempSync(join(tmpdir(),'exact-grant-'));
  const origin='wss://stream.example.com';
  const check=(source,grants,target='web')=>{
    socketFiles(root,origin,source,grants);
    return Bun.spawnSync([cli,'check',target,'--json'],{cwd:root});
  };
  try{
    const good=check(socketApp('WSS://stream.example.com:443',protocolHeader));
    expect(good.exitCode,good.stdout.toString()).toBe(0);
    for(const [source,grants,why] of [
      [socketApp(origin),[],'net.websocket '+origin],
      [socketApp(origin),['net.fetch https://stream.example.com'],'net.websocket '+origin],
      [socketApp(origin,'  header "Authorization" "token"\n'),undefined,'single-use ticket'],
      [socketApp('ws://127.0.0.1'),['net.websocket ws://127.0.0.1'],'loopback'],
      [socketApp(origin).replace(origin,'https://stream.example.com'),undefined,'event_streams'],
      [socketApp(origin).replace('socket book','socket absent'),undefined,'event_streams'],
      [socketApp(origin).replace('socket book','socket book\n  method "POST"'),undefined,'method'],
      [socketApp(origin).replace('resource last','resource other'),undefined,'event_streams']
    ]){
      const bad=check(source,grants);
      expect(bad.exitCode).toBe(1);
      expect(bad.stdout.toString()).toContain(why);
    }
    for(const host of ['windows','ios','macos','android','linux']){
      expect(check(socketApp(origin),undefined,host).stdout.toString()).toContain('WebSocket');
    }
  }finally{rmSync(root,{recursive:true,force:true});}
},30000);

test('WebSocket turns, idle deadline and retirement',async()=>{
  const root=mkdtempSync(join(tmpdir(),'exact-socket-'));
  const out=join(root,'site'),sockets=[],closes=[];
  const messages=[],protocols=[];
  const handshake=Promise.withResolvers();
  const barrier=Promise.withResolvers();
  let browser,serve;
  const server=Bun.serve({hostname:'127.0.0.1',port:0,
    async fetch(req,srv){
      if(new URL(req.url).pathname==='/barrier'){
        await barrier.promise;
        return Response.json(true);
      }
      if(req.headers.get('upgrade')==='websocket'){
        const offered=req.headers.get('Sec-WebSocket-Protocol');
        protocols.push(offered);
        await handshake.promise;
        const options=offered?{headers:{'Sec-WebSocket-Protocol':offered}}:{};
        if(srv.upgrade(req,options))return;
      }
      const {found}=await serve('/');
      return new Response(found.body,{headers:{'Content-Type':'text/html','Content-Security-Policy':found.policy}});
    },
    websocket:{
      open(ws){sockets.push(ws);},
      message(ws,text){
        const body=JSON.parse(text);
        messages.push(body);
        if(body.method==='SUBSCRIBE'){
          ws.send('{"price":10}');
          ws.send('{"price":11}');
        }
      },
      close(ws,code){closes.push([sockets.indexOf(ws),code]);}
    }
  });
  try{
    const origin='ws://127.0.0.1:'+server.port;
    socketFiles(root,origin,socketApp(origin.replace('ws:', 'wS:'),protocolHeader));
    const build=Bun.spawnSync([cli,'--static-web','build',root,'--dev','--out',out,'--json']);
    expect(build.exitCode,build.stdout.toString()).toBe(0);
    writeFileSync(out+'.json',build.stdout);
    serve=staticPublication(out);
    browser=await suiteBrowser();
    const page=await browser.newPage();
    await page.clock.install();
    await page.addInitScript(()=>{
      window.sockets=[];
      window.WebSocket=class extends WebSocket {
        constructor(...args){super(...args);window.sockets.push(this);}
      };
    });
    const show=(id,value)=>until(async()=>await page.getByTestId(id).textContent()===String(value),id+'='+value);
    const click=name=>page.getByRole('button',{name}).click();
    await page.goto(server.url.href);
    await page.waitForFunction(()=>window.sockets.length===1);
    await click('Ask');
    await show('result','InvalidStateError');
    handshake.resolve();
    await show('opens',1);
    await show('result','sent');
    await show('count',2);
    await show('price',11);
    expect(protocols).toEqual([protocol]);
    expect(messages).toEqual([{method:'SUBSCRIBE',params:['depth.200ms.SOL_USDC','trade.SOL_USDC']}]);
    await click('Batch');
    await until(()=>messages.length===4,'queued sends');
    expect(messages.slice(1).map(m=>m.method)).toEqual(['ONE','TWO','THREE']);
    await page.evaluate(()=>Object.defineProperty(window.sockets[0],'bufferedAmount',{value:1048577}));
    await click('Ask');
    await show('result','QuotaExceededError');
    await page.clock.fastForward(40000);
    sockets[0].send('{"price":10}');
    await show('price',10);
    await page.clock.fastForward(40000);
    await show('count',3);
    await show('rejected','QuotaExceededError');
    const held=page.waitForRequest('**/barrier');
    await click('Hold');
    await held;
    await click('Reconnect');
    await show('opens',2);
    barrier.resolve();
    await show('count',5);
    expect(messages.slice(4).map(m=>m.method)).toEqual(['SUBSCRIBE']);
    expect(await page.getByTestId('rejected').textContent()).toBe('InvalidStateError');
    await until(()=>closes.length===1,'refresh close');
    expect(closes).toEqual([[0,1000]]);
    await page.evaluate(()=>window.sockets[0].dispatchEvent(new MessageEvent('message',{data:'{"price":99}'})));
    await show('price',11);
    await page.clock.fastForward(60001);
    await show('ends',1);
    await show('error','Stream idle');
    await click('Ask');
    await show('result','InvalidStateError');
    for(const [i,frame] of [new Uint8Array([0]),'é'.repeat(32769),'{}'].entries()){
      await click('Reconnect');
      await show('opens',3+i);
      await show('count',7+i*2);
      sockets[2+i].send(frame);
      await show('ends',2+i);
      if(!i)await show('error','Binary WebSocket message');
      if(i===1)await show('error','Event exceeds 64 KiB');
      await show('count',7+i*2);
    }
    await click('Reconnect');
    await show('opens',6);
    await show('count',13);
    await click('Follow');
    await until(()=>closes.length===6,'gate close');
    await show('result','InvalidStateError');
    await click('Follow');
    await show('opens',7);
    await show('count',15);
    sockets[6].close(1000);
    await show('ends',5);
    await show('error','ok');
    await click('Reconnect');
    await show('count',17);
    await page.goto('about:blank');
    await until(()=>closes.length===8,'page close');
    expect(closes.slice(-3)).toEqual([[5,1000],[6,1000],[7,1000]]);
    expect(messages.map(m=>m.method)).not.toContain('ASK');
    expect(messages.map(m=>m.method)).not.toContain('LEAVE');
  }finally{
    barrier.resolve();
    await browser?.close();
    server.stop(true);
    rmSync(root,{recursive:true,force:true});
  }
},45000);

test('a socket that closes before its first message leaves the placeholder',async()=>{
  const root=mkdtempSync(join(tmpdir(),'exact-socket-first-'));
  const out=join(root,'site'),sockets=[];
  let browser,serve;
  const server=Bun.serve({hostname:'127.0.0.1',port:0,
    async fetch(req,srv){
      if(req.headers.get('upgrade')==='websocket'&&srv.upgrade(req))return;
      const {found}=await serve('/');
      return new Response(found.body,{headers:{'Content-Type':'text/html','Content-Security-Policy':found.policy}});
    },
    websocket:{open(ws){sockets.push(ws);},message(){}}
  });
  try{
    const origin='ws://127.0.0.1:'+server.port;
    writeFileSync(join(root,'app.json'),JSON.stringify({app:{id:'dev.exact.first',name:'First'},
      grants:['net.websocket '+origin],event_streams:{last:{on_event:'received',on_end:'ended'}}}));
    writeFileSync(join(root,'app.contract'),`type Book = { price: number }
source book() -> Book:
  url "${origin}/ws"
component App:
  state ends = 0
  state seen = 0
  resource last = book() as shape Book else empty()
  action received:
    seen = seen + 1
  action ended:
    ends = ends + 1
  action again:
    refresh last
  view:
    column:
      text (current(last) ? "current" : "placeholder") testId="current"
      text ends testId="ends"
      text seen testId="seen"
      button "Again" press=again
`);
    const build=Bun.spawnSync([cli,'--static-web','build',root,'--dev','--out',out,'--json']);
    expect(build.exitCode,build.stdout.toString()).toBe(0);
    writeFileSync(out+'.json',build.stdout);
    serve=staticPublication(out);
    browser=await suiteBrowser();
    const page=await browser.newPage();
    const show=(id,value)=>until(async()=>await page.getByTestId(id).textContent()===String(value),id+'='+value);
    const again=async count=>{
      await page.getByRole('button',{name:'Again'}).click();
      await until(()=>sockets.length===count,'connection '+count);
    };
    await page.goto(server.url.href);
    await until(()=>sockets.length===1,'connection 1');
    sockets[0].close(1000);
    await show('ends',1);
    await show('current','placeholder');
    await again(2);
    sockets[1].send('{"price":10}');
    await show('seen',1);
    await show('current','current');
    sockets[1].close(1000);
    await show('ends',2);
    await show('current','current');
    await again(3);
    sockets[2].close(1000);
    await show('ends',3);
    await show('current','current');
  }finally{
    await browser?.close();
    server.stop(true);
    rmSync(root,{recursive:true,force:true});
  }
},30000);
