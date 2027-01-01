/*path-params{*/const /*reserved{*/formatPath/*}else{*/routePathname/*}reserved*/=(row,params)=>'/'+/*spelling{*/(row.spell||row.parts)/*}else{*/row.parts/*}spelling*/.map(p=>params&&p.startsWith(':')?urlEncode(params[p.slice(1)]??''):p).join('/');
/*reserved{*/function routePathname(row,params){
  const path=formatPath(row,params),owner=routeURL(path,null).row;
  if(owner!==row)urlRefuse('UnknownRoute',row.name,path+' belongs to '+owner.name+'. Choose a different path value.');
  return path;
}/*}else{*//*}reserved*/
function routeParams(row,parts,values){
  const params=Object.create(null);
  row.parts.forEach((p,i)=>{
    if(p.startsWith(':')){
      const k=p.slice(1);
      if(values.has(k))urlRefuse('Duplicate',k,'put a path parameter only in the path');
      values.set(k,params[k]=parts[i]);
    }
  });
  return params;
}/*}else{*/const routePathname=row=>'/'+/*spelling{*/(row.spell||row.parts)/*}else{*/row.parts/*}spelling*/.join('/');/*}path-params*/
/*typed{*/function routeCheckType(row,name,v){
  const t=row.types?.[name];
  if(!t)return;
  if(t==='u'){if(!/^(0|[1-9]\d*)$/.test(v)||Number(v)>9007199254740991)urlRefuse('Type',name,'use an exact binary64 unsigned integer (0..=9007199254740991)');}
  else if(t==='i'){if(!/^(0|-?[1-9]\d*)$/.test(v)||Math.abs(Number(v))>9007199254740991)urlRefuse('Type',name,'use an exact binary64 signed integer (-9007199254740991..=9007199254740991)');}
  else if(t==='b'){if(v!=='true'&&v!=='false')urlRefuse('Type',name,'use true or false');}
  else if(Array.isArray(t)&&!t.includes(v))urlRefuse('Type',name,'use a declared enum variant');
}/*}else{*//*}typed*/
/*numbered{*/const numberedQueries=/*numbered.names*/;
function numberedQuery(key){
  const m=/^(.+)-[1-9][0-9]*$/.exec(key);
  return !!m&&numberedQueries.includes(m[1]);
}/*}else{*//*}numbered*/
function routeURL(raw,external=false/*root-match{*/,matchOnly/*}else{*//*}root-match*/){
  const [base,h]=raw.split(/#(.*)/s),[path,q]=base.split(/\?(.*)/s);
  /*opening{*//*}else{*/const fragment=h?new URL('http://x/#'+h).hash.slice(1):'';/*}opening*/
  const values=new Map();
  for(const pair of q?q.split('&'):[]){
    const [k,v]=pair.split(/=(.*)/s);
    let key;
    try{key=urlDecode(k)}catch(e){if(!external&&v!=null)throw e}
    if(external&&!(key=='_context'||key?.startsWith('_outlet.'))/*queries{*/&&!queryNames.includes(key)/*numbered{*/&&!numberedQuery(key)/*}else{*//*}numbered*//*}else{*//*}queries*/)continue;
    if(v==null)urlRefuse('Syntax',pair,'write each query parameter as name=value');
    const value=urlDecode(v);
    if(values.has(key))urlRefuse('Duplicate',key,'supply each parameter exactly once');
    values.set(key,value);
  }
  const context=values.get('_context'),outlets=[...values].filter(([k])=>k.startsWith('_outlet.'));
  for(const [k]of outlets)if(!/^(?!\d)[\w$]+$/.test(k.slice(8)))urlRefuse('Syntax',k,'use a declared outlet name');
  if(/*root-match{*/!matchOnly&&/*}else{*//*}root-match*/!/^\/(?!\/)[^?#\\]*$/.test(path))urlRefuse('Syntax','path','use an origin-relative path without a fragment or backslash');
  let segments=path==='/'?[]:path.slice(1).split('/').map(/*root-match{*/matchOnly?s=>{try{return urlDecode(s)}catch{return s}}:/*}else{*//*}root-match*/urlDecode);
  /*redirects{*/let redirected=false,status;
  for(const [rParts,toRoute,pMap,rStatus]of routeRedirects){
    if(rParts.length!==segments.length)continue;
    const bound=Object.create(null);
    let ok=true;
    for(let i=0;i<rParts.length;i++){
      const rp=rParts[i],sv=segments[i];
      if(rp.startsWith(':')){if(!sv||sv==='.'||sv==='..'||/[\/\\\0]/.test(sv)){ok=false;break;}bound[rp.slice(1)]=sv;}
      else if(rp!==sv){ok=false;break;}
    }
    if(ok){
      const target=routeRows.find(r=>!r.notfound&&r.name===toRoute);
      segments=target.parts.map(/*escaped{*/(tp,i)/*}else{*/tp/*}escaped*/=>tp.startsWith(':')?bound[pMap.find(([d])=>d===tp.slice(1))[1]]:/*escaped{*/(target.literals||target.parts)[i]/*}else{*/tp/*}escaped*/);
      redirected=true;status=rStatus;break;
    }
  }/*}else{*//*}redirects*/
  let row=/*literal-first{*/routeRows.find(r=>/*fallback{*/!r.notfound&&/*}else{*//*}fallback*/r.parts.length===segments.length&&r.parts.every((p,i)=>!p.startsWith(':')&&/*escaped{*/(r.literals||r.parts)[i]/*}else{*/p/*}escaped*/===segments[i]))||/*}else{*//*}literal-first*/
    routeRows.find(r=>/*fallback{*/!r.notfound&&/*}else{*//*}fallback*/r.parts.length===segments.length&&r.parts.every((p,i)=>/*path-params{*/p.startsWith(':')?!!segments[i]/*static-pages{*/&&(!r.pages||r.pages.includes(segments[i]))/*}else{*//*}static-pages*/:/*}else{*//*}path-params*//*escaped{*/(r.literals||r.parts)[i]/*}else{*/p/*}escaped*/===segments[i]));
  /*fallback{*/const unmatched=!row;
  if(unmatched)row=routeRows.find(r=>r.notfound);
  else/*}else{*/if(!row)urlRefuse('UnknownRoute',path,'open a URL the app declares');/*}fallback*/{
    values.delete('_context');
    for(const [k]of outlets)values.delete(k);
  }
  /*root-match{*/if(matchOnly)return {row};
  /*}else{*//*}root-match*/const params=/*path-params{*/routeParams(row,segments,values)/*}else{*/{}/*}path-params*/;
  /*names-only{*/const keys=[...values.keys()]/*keep-order{*//*}else{*/.sort()/*}keep-order*/;
  for(const k of keys)/*path-params{*/if(!row.parts.includes(':'+k))/*}else{*//*}path-params*/urlRefuse('UnknownParameter',k,'use a parameter declared on this destination');
  /*path-params{*/for(const k of keys)if(/^[.]{0,2}$|[\/\\\0]/.test(values.get(k)))urlRefuse('Type',k,'exclude ., .., separators and NUL from path segments');/*}else{*//*}path-params*/
  /*}else{*/const ordered=[...values]/*keep-order{*//*}else{*/.sort(([a],[b])=>a<b?-1:a>b?1:0)/*}keep-order*/;
  /*scoped{*/const allowed=row.queries||queryNames,kept=[];
  for(const [name,value]of ordered){
    if(/*path-params{*/row.parts.includes(':'+name)/*}else{*/false/*}path-params*/){kept.push([name,value]);continue;}
    if(!allowed.includes(name)/*numbered{*/&&!numberedQuery(name)/*}else{*//*}numbered*/){if(external)continue;urlRefuse('UnknownParameter',name,'use a parameter declared on this destination');}
    kept.push([name,value]);
  }/*}else{*/for(const [name]of ordered)
    if(/*queries{*/!queryNames.includes(name)/*}else{*/true/*}queries*//*path-params{*/&&!row.parts.includes(':'+name)/*}else{*//*}path-params*//*numbered{*/&&!numberedQuery(name)/*}else{*//*}numbered*/)urlRefuse('UnknownParameter',name,'use a parameter declared on this destination');/*}scoped*/
  /*path-params{*/for(const [name,value]of ordered)if(row.parts.includes(':'+name)&&(!value||value==='.'||value==='..'||/[\/\\\0]/.test(value)))urlRefuse('Type',name,'exclude ., .., separators and NUL from path segments');/*}else{*//*}path-params*//*}names-only*/
  /*typed{*/for(const [name,value]of /*query.list*/)routeCheckType(row,name,value);/*}else{*//*}typed*/
  /*scoped{*/if(/*reserved{*/external!==null&&/*}else{*//*}reserved*/row.req)for(const req of row.req)if(!kept.some(([n])=>n===req))urlRefuse('Missing',req,'supply the required query parameter');/*}else{*//*}scoped*/
  /*contexts{*/let ctxUrl,ctxParsed;
  if(context!==undefined){
    const child=routeURL(context);
    if(/*shared-contexts{*/row.defaultContext===undefined||!/*context.names*//*}else{*/!row.contexts||!row.contexts/*}shared-contexts*/.includes(child.row.name))urlRefuse('Placement',child.row.name,'choose a context allowed by the destination');
    if(!(child.row.name===row.defaultContext&&!child.url.includes('?'))){ctxUrl=child.url;ctxParsed=child;}
  }/*}else{*/if(context!==undefined)urlRefuse('Placement',routeURL(context).row.name,'choose a context allowed by the destination');/*}contexts*/
  for(const [name,value]of outlets){routeURL(value);urlRefuse('Placement',name.slice(8),'declare this outlet on its owning destination');}
  /*queries{*/const /*contexts{*/qPairs/*}else{*/suffix/*}contexts*/=/*query.list*//*path-params{*/.filter(([n])=>!row.parts.includes(':'+n))/*}else{*//*}path-params*/
    /*contexts{*/.slice();
  if(ctxUrl!==undefined){qPairs.push(['_context',ctxUrl]);qPairs.sort((a,b)=>a[0]<b[0]?-1:a[0]>b[0]?1:0);}
  const suffix=qPairs/*}else{*//*}contexts*/.map(([n,v])=>urlEncode(n)+'='+urlEncode(v)).join('&');/*}else{*//*}queries*/
  return {row,params,url:/*suffixed{*/(/*}else{*//*}suffixed*//*fallback{*/unmatched?new URL('http://x/'+segments.map(urlEncode).join('/')).pathname:/*}else{*//*}fallback*//*reserved{*/formatPath/*}else{*/routePathname/*}reserved*/(row,params)/*queries{*/)+(suffix?'?'+suffix:'')/*}else{*//*contexts{*/)+(ctxUrl===undefined?'':'?_context='+urlEncode(ctxUrl))/*}else{*//*}contexts*//*}queries*//*opening{*//*}else{*/,fragment/*redirects{*/,redirected,status/*}else{*//*}redirects*//*}opening*//*contexts{*/,ctx:ctxParsed/*}else{*//*}contexts*/};
}
