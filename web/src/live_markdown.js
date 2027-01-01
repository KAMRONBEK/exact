// Only the module loads asynchronously. Never capture a node or a source
// across that boundary. The new turn reads the current document.
let liveReader,readerWarning=false/*dev{*/,linkWarning=false/*}else{*//*}dev*/;
function readerWarn(){
  if(!readerWarning)console.warn('Exact could not load live Markdown. Showing literal text.');
  readerWarning=true;
}
function readerUnavailable(){
  liveReader=null;
  readerWarn();
}
/*wait{*/// Check after the turn that places the node. A list can mount many rows in one turn.
const readerNodes=new Set();
/*pages{*/let readerCover;
/*}else{*//*}pages*//*file{*/let readerAsks=false,readerFailed,readerTimer,readerPause=2000;
/*}else{*//*}file*/function ensureReader(node){
  if(liveReader!==undefined||readerNodes.has(node))return;
  readerNodes.add(node);
  /*file{*/if(readerFailed===undefined)/*}else{*//*}file*/queueMicrotask(askReader);
  /*file{*/else{
    // After a failure, new rows ask at most once a second.
    clearTimeout(readerTimer);
    readerTimer=setTimeout(askReader,readerFailed+1000-performance.now());
  }
  /*}else{*//*}file*/
}
/*file{*/function readerRefused(){
  readerAsks=false;
  readerFailed=performance.now();
  clearTimeout(readerTimer);
  readerTimer=setTimeout(askReader,readerPause);
  readerPause=Math.min(readerPause*2,36e5);
  readerWarn();
}
addEventListener('online',()=>{readerPause=2000;askReader();});
/*}else{*//*}file*/async function askReader(){
  if(liveReader!==undefined||/*file{*/readerAsks||/*}else{*//*}file*/hidden)return;
  for(const node of readerNodes)if(!r.contains(node))readerNodes.delete(node);
  /*panels{*/r.removeEventListener('toggle',askReader,true);
  /*}else{*//*}panels*//*pages{*/readerCover?.disconnect();
  removeEventListener('resize',askReader);
  /*}else{*//*}pages*/if(!readerNodes.size)return;
  /*covered{*/// A page under a sheet is inert but in view. Only its style tells.
  if([...readerNodes].every(node=>node.closest('COVERED')?.checkVisibility({visibilityProperty:true})===false)){
    /*panels{*/r.addEventListener('toggle',askReader,true);
    /*}else{*//*}panels*//*pages{*/readerCover??=new MutationObserver(askReader);
    readerCover.observe(r,{subtree:true,childList:true,attributeFilter:['inert','navigationpresentation','data-route-list','data-route-pane','data-route-top','data-route-width']});
    // A media query alone can show a list.
    addEventListener('resize',askReader);
    /*}else{*//*}pages*/return;
  }
  /*}else{*//*}covered*//*file{*/readerAsks=true;
  let bytes;
  try{
    // The cache can hold the answer that failed.
    const reply=await fetch('//*path*/',{integrity:'sha256-/*integrity*/',cache:readerFailed===undefined?'default':'reload'});
    bytes=await reply.arrayBuffer();
  }catch{return readerRefused();}
  await startReader(bytes);
  /*}else{*/loadReader();
  /*}file*/readerNodes.clear();
}
/*}else{*//*}wait*//*inline{*/function /*panels{*/loadReader/*}else{*/ensureReader/*}panels*/(){
  if(liveReader!==undefined)return;
  liveReader=null;
  Promise.resolve().then(()=>startReader(Uint8Array.from(atob('/*reader*/'),c=>c.charCodeAt(0))));
}
/*}else{*//*}inline*/
async function startReader(bytes){
  try{
    const {instance}=await WebAssembly.instantiate(bytes);
    if(hidden)return;
    liveReader=instance.exports;
    /*editor{*/for(const editor of r.querySelectorAll('[data-exact-editor]'))editor._styled?.refresh();
    const field=document.activeElement;
    if(field?.hasAttribute('data-exact-editor')){
      field.dispatchEvent(new Event('select'));
      if(field===document.activeElement)field.dispatchEvent(new Event('selectionchange'));
    }/*}else{*//*}editor*/
    if(turn(()=>{})!=='Accepted')readerUnavailable();
  }catch{readerUnavailable();}
}
// The part of a text that the reader takes: all of it, or its whole lines within 64 KiB,
// without the blank lines at their end. Undefined when only blank lines fit.
function readerPart(text){
  const {read}=new TextEncoder().encodeInto(text,new Uint8Array(65536));
  if(read===text.length)return text;
  let end=text.lastIndexOf('\n',read);
  for(let at;(at=end-(text[end-1]==='\r'))>0&&text[at-1]==='\n';)end=at-1;
  const part=text.slice(0,Math.max(end,0));
  if(part.trim())return part;
}
// The rest of a text over the limit, as its source. The line break before it ends the last
// line above, so a selection across both has it. A table ends without one.
function pushRest(rows,text,end,key){
  const table=rows.at(-1)?.tag==='div';
  let last=rows;
  // An item without text has only its marker, a `span`. A link does not take the line break.
  while(last.at(-1)?.children&&!/^(a|span)$/.test(last.at(-1).tag))last=last.at(-1).children;
  const attrs={style:'white-space:pre-wrap;'};
  if(!table)last.push({tag:'span',key:'break-'+key,attrs,text:'\n',range:[end,end+1]});
  rows.push({tag:'div',key:'rest-'+key,attrs,text:text.slice(end+1),range:[end+1,text.length]});
}
// The keyed element owns its current source and rendered result. Removing
// the element releases both, and moving it preserves both.
function patchMarkdown(node,{text,key/*mapped{*/,mapped/*}else{*//*}mapped*//*atoms{*/,kinds,faces,atompress/*}else{*//*}atoms*/}){
  /*editor{*/const links=node.dataset.markdownPreview==='true'?1:node.dataset.markdownLinks==='true'?2:0;
  const tables=node.dataset.markdownTables==='true',mode=links+(tables?4:0);
  if(node._mode!==mode){
    if(node._mode&1)node.removeAttribute('title');
    node._markdown=null;
  }
  node._mode=mode;/*}else{*//*}editor*//*atoms{*/
  if(kinds&&(node._faces!==faces||node._markdown!==text)){
    node._faces=faces;
    const atoms=atomTables(text,kinds,faces,atompress);
    if(node._atoms?.join()!==atoms.join())node._markdown=null;
    node._atoms=atoms;
  }/*}else{*//*}atoms*/
  if(text)ensureReader(node);
  if(liveReader&&node._markdown===text)return;/*preview{*/
  // Markdown delimiters can change without changing any rendered text.
  const preview=node.parentElement,range=preview?._sourceRange;
  if(liveReader&&node._markdown!==undefined&&range)
    queueMicrotask(()=>clearSource(preview,range));/*}else{*//*}preview*/
  const part=liveReader?readerPart(text):undefined;
  let children=part!==undefined&&liveMarkdown(part,key/*mapped{*/,mapped/*icons{*/||!!kinds/*}else{*//*}icons*//*}else{*//*}mapped*//*editor{*/,links,tables,false/*}else{*//*}editor*//*atoms{*/,node._atoms/*}else{*//*}atoms*/);
  node._markdown=liveReader?text:undefined;
  node._text=null;
  if(children&&part.length<text.length/*editor{*/&&links!==1/*}else{*//*}editor*/)pushRest(children,text,part.length,key);
  /*editor{*/if(children&&links===1){
    const caption=readerCaption(children).trim().split('\n',1)[0];
    if(caption||part===text){
      node._rows=node._ranges=null;
      node.title=caption;node.textContent=caption;
      return;
    }
    // No line within the limit has words.
    children=undefined;
  }/*}else{*//*}editor*//*ranges{*/
  /*mapped{*/if(mapped)/*}else{*//*}mapped*/node._ranges=children&&leaves(children).map(({text,range})=>[text.length,...range]);/*}else{*//*}ranges*/
  if(children){
    if(!node.firstElementChild)node.textContent='';
    patch(node,children);/*preview{*/
    if(preview?.hasAttribute('data-markdown-source')&&node._ranges&&text.includes('\n'))
      node._ranges=sourceLines(text,node._ranges,node.textContent);/*}else{*//*}preview*/
    /*editor{*/if(links===2)for(const a of node.querySelectorAll('a')){
      a.onclick=e=>e.stopPropagation();
      a.onkeydown=e=>{if(e.key==='Enter')e.stopPropagation()};
    }/*}else{*//*}editor*/
  }else{
    node._rows=null;/*editor{*/
    if(links===1)node.removeAttribute('title');/*}else{*//*}editor*/
    if(node.firstElementChild||node.textContent!==text)node.textContent=text;
  }
}
/*editor{*/function readerCaption(rows){
  return rows.map(row=>{
    if(row.tag==='tbody')return '';
    if(row.tag==='tr')return '\n'+row.children.map(c=>readerCaption(c.children)).join(' · ')+'\n';
    return row.text??readerCaption(row.children);
  }).join('');
}/*}else{*//*}editor*//*ranges{*/
function leaves(rows){return rows.flatMap(row=>row.children?leaves(row.children):[row])}/*}else{*//*}ranges*//*editor{*/
function tablePieces(text,key,links,parts/*atoms{*/,atoms/*}else{*//*}atoms*/){
  let pos=0,total=0;
  const next=()=>{const n=parts.getUint32(pos,true);pos+=4;return n};
  function piece(cell){
    const a=next(),b=next(),source=text.slice(a,b),id='p'+pos+'-'+key;
    const runs=liveMarkdown(source,id,links,false,cell/*atoms{*/,atoms,a/*}else{*//*}atoms*/)??[{tag:'span',key:id,attrs:{},text:source,range:[0,b-a]}];
    for(const run of leaves(runs))run.range=run.range.map(n=>n+a);
    return runs;
  }
  const box=(tag,children,attrs={})=>({tag,children,attrs,key:tag+pos+'-'+key});
  const out=[];
  while(pos<parts.byteLength){
    const n=next();
    if(!n)out.push(...piece(false));
    else{
      const rows=[],width=parts.getUint32(pos,true),at=parts.getUint32(pos+4,true);
      const line=text.slice(text.indexOf('\n',at)+1).split('\n',1)[0];
      const rule=line.match(/:?-+:?/g)??[];
      if(rule.length!==width)return;
      // Empty cells fill short rows. A short source can ask for millions of them.
      total+=n*width;
      const align=rule.map(s=>!s.endsWith(':')?'left':s.startsWith(':')?'center':'right');
      for(let r=0;r<n;r++){
        const cells=[],size=next();
        for(let c=0;c<(total>65536?Math.min(size,width):width);c++){
          const runs=c<size?piece(true):[],style='text-align:'+align[c]+';';
          const cell=r===0?box('th',runs,{style,scope:'col'}):box('td',runs,{style});
          cell.key+='-'+c;
          cells.push(cell);
        }
        if(size>width)pos+=8*(size-width);
        rows.push(box('tr',cells));
      }
      out.push(box('div',[box('table',[box('thead',rows.slice(0,1)),box('tbody',rows.slice(1))])],{class:'exact-markdown-table'}));
    }
  }
  return out;
}/*}else{*//*}editor*/
/*editor{*/function markdownLink(raw){
  if(!/^(https?:\/\/[^/]|\/(?!\/))/i.test(raw)||/[\\\u0000-\u0020\u007f]/.test(raw))return;
  try{
    const url=new URL(raw,location.href);
    if(['https:','http:'].includes(url.protocol)&&!url.username&&!url.password)
      return {href:url.href,target:'_blank',rel:'external noopener noreferrer'};
  }catch{}
}/*}else{*//*}editor*/
/*atoms{*/// Only a face whose source is in the text can change the labels.
function atomTables(text,kinds,faces,press){
  const rows=(faces??[]).filter(([source])=>text.includes(source));/*icons{*/
  // Keep artwork out of the parser input. An icon-only change still invalidates the row.
  const icons=rows.map(([source,,icon])=>[source,icon]);/*}else{*//*}icons*/
  return [kinds,JSON.stringify(rows.map(([source,label,,title,color,backgroundColor,direction,ariaLabel])=>
    ({source,label,title,color:/*theme{*/atomColor(color)/*}else{*/color/*}theme*/,backgroundColor:/*theme{*/atomColor(backgroundColor)/*}else{*/backgroundColor/*}theme*/,direction,ariaLabel}))),press/*icons{*/,JSON.stringify(icons),new Map(icons)/*}else{*//*}icons*/];
}/*}else{*//*}atoms*/function liveMarkdown(text,key/*mapped{*/,mapped/*}else{*//*}mapped*//*editor{*/,links,tables,cell/*}else{*//*}editor*//*atoms{*/,atoms,base=0/*}else{*//*}atoms*/){
  try{
    const bytes=new TextEncoder().encode(text);
    const reader=liveReader,addr=reader.prepare(bytes.length);
    new Uint8Array(reader.memory.buffer,addr,bytes.length).set(bytes);
    /*editor{*/if(tables&&text.includes('|')){
      const start=reader.tables();
      if(start)return tablePieces(text,key,links,new DataView(reader.memory.buffer.slice(start,start+reader.size()))/*atoms{*/,atoms/*}else{*//*}atoms*/);
    }/*}else{*//*}editor*//*atoms{*/
    const split=bytes.length;
    let keys=split;
    if(atoms){
      const [kinds,faces]=atoms,encode=new TextEncoder(),input=encode.encode(text+kinds+faces);
      keys=encode.encode(text+kinds).length;
      const at=reader.prepare(input.length);
      if(!at)return;
      new Uint8Array(reader.memory.buffer,at,input.length).set(input);
    }/*}else{*//*}atoms*/
    const start=reader.parse(/*mapped{*/mapped/*}else{*//*editor{*/links+(cell?4:0)/*}else{*//*atoms{*/0/*}else{*//*}atoms*//*}editor*//*}mapped*//*atoms{*/,split,keys,atoms?.[2]?base:-1/*}else{*//*}atoms*/);
    if(start){
      const view=new DataView(reader.memory.buffer,start,reader.size());
      const decode=new TextDecoder(),open=[];
      let children=[],parent=key;
      for(let pos=0;pos<view.byteLength;){
        const flags=view.getUint8(pos);
        if(flags===129){
          [children,parent]=open.pop();pos++;
          continue;
        }
        if(flags===128){
          const size=view.getUint32(pos+1,true);
          let [tag,attrs]=JSON.parse(decode.decode(new Uint8Array(view.buffer,start+pos+5,size)));
          /*editor{*/if(tag==='a'){attrs=markdownLink(attrs.href);if(!attrs)[tag,attrs]=['span',{}];}/*}else{*//*}editor*/
          // A patch keeps an attribute that a row no longer has. Only a number and a style can go.
          const row={tag,attrs:{style:'',...attrs},children:[],key:'m'+tag+(attrs.value?'v':'')+children.length+'-'+parent};
          children.push(row);open.push([children,parent]);
          ({children,key:parent}=row);pos+=5+size;
          continue;
        }
        const weight=view.getUint16(pos+1,true);
        const scale=view.getFloat32(pos+3,true),len=view.getUint32(pos+7,true);
        pos+=11;
        /*offsets{*//*mapped{*/let range;if(mapped){/*}else{*//*}mapped*/const a=view.getInt32(pos,true),b=view.getInt32(pos+4,true);
        pos+=8;/*mapped{*/range=a<0?[]:[a,b];}/*}else{*//*}mapped*//*}else{*//*}offsets*//*editor{*/
        let link;
        if(links>2){
          const size=view.getUint32(pos,true);pos+=4;
          if(size)link=markdownLink(decode.decode(new Uint8Array(view.buffer,start+pos,size)));
          pos+=size;
        }/*}else{*//*}editor*//*atoms{*/
        let atom;
        if(flags&16){
          const size=view.getUint32(pos,true);pos+=4;
          atom=JSON.parse(decode.decode(new Uint8Array(view.buffer,start+pos,size)));
          pos+=size;
        }/*}else{*//*}atoms*/
        let style='white-space:pre-wrap;';
        if(weight)style+='font-weight:'+weight+';';
        if(scale!==1)style+='font-size:'+scale+'em;';
        if(flags&1)style+='font-style:italic;';
        if(flags&2)style+='font-family:monospace;';
        if(flags&4)style+='text-decoration:line-through;';
        if(flags&8)style+='opacity:.62;';
        /*atoms{*/// A patch sets attributes and removes none, so a label with others is another element.
        let shape='';
        if(atom){
          atom.style=style+atom.style;/*icons{*/
          const icon=atoms[4].get(text.slice(.../*iconRange{*/range/*}else{*/[a,b]/*}iconRange*/));
          if(icon)atom['data-exact-icon']=icon;/*}else{*//*}icons*/
          shape='p'+['role','aria-label','title','dir'/*icons{*/,'data-exact-icon'/*}else{*//*}icons*/].map(name=>+(name in atom)).join('');
        }/*}else{*//*}atoms*/children.push({tag:'span',key:'m'+/*atoms{*/shape+/*}else{*//*}atoms*/children.length+'-'+parent,attrs:{style/*editor{*/,...link/*}else{*//*}editor*//*atoms{*/,...atom/*}else{*//*}atoms*/},
          /*editor{*/range:a<0?[]:[a,b],/*}else{*//*}editor*//*mapped{*/range,/*}else{*//*}mapped*/text:decode.decode(new Uint8Array(view.buffer,start+pos,len))});
        pos+=len;
      }
      return children;
    }
    /*dev{*/if(!linkWarning)console.warn('A Markdown text shows its source because it holds a link or an image. To format it, add "markdown-links" to `data` in app.json and set data-markdown-links="true" on the text.');
    linkWarning=true;/*}else{*//*}dev*/
  }catch{readerUnavailable();}
}
