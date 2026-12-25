const sheetShown=new Set();
function routeSheet(visit,row){
  const stack=[nav.stack,...(nav.tabs||[]).map(tab=>tab[1])].find(stack=>stack.some(e=>e[0]===visit?.[0]));
  const under=stack?.[stack.findIndex(e=>e[0]===visit[0])-1];
  const spec=under&&sheetShown.has(under[0])&&routeSheets['$'+visit[1]];
  if(!spec)return row;
  const [stops,width]=spec;
  /*submit{*/if(row.tag==='form'){
    const attrs={style:''};
    for(const name in row.attrs)if(name.startsWith('data-')){
      attrs[name]=row.attrs[name];
      delete row.attrs[name];
    }
    row={key:row.key,attrs,inert:row.inert??row.children[0].inert,children:[row]};
  }
  /*}else{*//*}submit*/const attrs=row.attrs;
  if(stops.length)delete attrs.navigationdetent;
  attrs['data-route-sheet']=visit[0];
  attrs['data-route-modal']=visit[0];
  attrs.navigationpresentation='modal';
  attrs.role='dialog';
  attrs['aria-modal']='true';
  attrs['aria-label']??=visit[1];
  if(width)attrs['data-sheet-width']=width;
  /*resize{*/if(stops.length>1){
    if(row.text!==undefined){
      row.children=[{tag:'span',key:'text',attrs:{},text:row.text}];
      delete row.text;
    }
    row.children=[{
      tag:'button',key:'resize',attrs:{type:'button','aria-label':'Resize','data-sheet-resize':''},children:[]
    },...row.children];
  }
  /*}else{*//*}resize*/row.tag='dialog';
  row.sheet=stops;
  return row;
}
function routeSheetMount(node,{sheet:stops,attrs}){
  if(stops.length&&!node.hasAttribute('navigationdetent'))node.setAttribute('navigationdetent',stops[0]);
  if(node.inert){
    if(node.open)node.close();
    return;
  }
  const heading=node.querySelector('h1,h2,h3,h4,h5,h6,[role=heading]');
  if(heading){
    heading.id||='exact-sheet-'+node.dataset.routeSheet;
    node.setAttribute('aria-labelledby',heading.id);
  }else if(!attrs['aria-labelledby'])node.removeAttribute('aria-labelledby');
  if(node.open)return;
  queueMicrotask(()=>{
    if(node.isConnected&&!node.inert&&!node.open)node.showModal();
  });
  if(node._sheet)return;
  node._sheet=true;
  const back=()=>{
    if(node.inert||!node.isConnected)return;
    const owner=node.closest('[data-sheet-back]'),name=owner?.dataset.sheetBack;
    if(name){
      const matches=n=>(n.id===name||n.id.startsWith(name+'@'))&&!n.closest('[inert]');
      const control=[...node.querySelectorAll('[id]')].find(matches)||
        [...owner.querySelectorAll('[id]')].find(n=>matches(n)&&!n.closest('[data-route-pane],[data-route-top]'));
      if(control){control.click();return}
    }
    turn(()=>{nav=routeMove('back',nav);});
  };
  node.addEventListener('cancel',e=>{
    if(e.defaultPrevented)return;
    e.preventDefault();
    back();
  });
  node.addEventListener('click',e=>{
    if(e.target!==node||e.defaultPrevented)return;
    const box=node.getBoundingClientRect();
    if(e.clientY<box.top||e.clientY>=box.bottom||e.clientX<box.left||e.clientX>=box.right)back();
  });
  /*resize{*/if(stops.length>1)routeResize(node,stops);/*}else{*//*}resize*/
}
/*resize{*/function routeResize(node,stops){
  const button=node.querySelector('[data-sheet-resize]');
  let selected=0,drag,dragged;
  const set=i=>node.setAttribute('navigationdetent',stops[i]);
  button.addEventListener('click',e=>{
    if(!dragged||!e.detail)set(selected=(selected+1)%stops.length);
  });
  button.onpointerdown=e=>{
    if(!e.isPrimary||e.button!==0)return;
    dragged=false;
    const heights=stops.map((_,i)=>{
      set(i);
      return node.getBoundingClientRect().height;
    });
    set(selected);
    drag={id:e.pointerId,y:e.clientY,heights,height:heights[selected]};
    button.setPointerCapture(e.pointerId);
  };
  button.onpointermove=e=>{
    if(e.pointerId!==drag?.id)return;
    const dy=drag.y-e.clientY;
    if(!dragged&&Math.abs(dy)<4)return;
    dragged=true;
    const h=drag.heights;
    drag.height=Math.max(Math.min(...h),Math.min(Math.max(...h),h[selected]+dy));
    node.style.setProperty('height',drag.height+'px','important');
  };
  button.onpointerup=button.onlostpointercapture=e=>{
    if(e.pointerId!==drag?.id)return;
    if(dragged){
      if(e.type==='pointerup'){
        const distance=i=>Math.abs(drag.heights[i]-drag.height);
        for(let i=0;i<stops.length;i++)if(distance(i)<distance(selected))selected=i;
      }
      node.style.removeProperty('height');
      set(selected);
    }
    drag=null;
  };
}/*}else{*//*}resize*/
