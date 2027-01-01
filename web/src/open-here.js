// `openURL(url, target="_self")`. It opens no window, so it needs no recent press.
function openHere([raw/*answer{*/,id/*}else{*//*}answer*/]/*answer{*/,key/*}else{*//*}answer*/){
  /*answer{*/let value='opened';
  /*}else{*//*}answer*/try{
    /*address*/
    /*routed{*/// The server answers this address, also where the app has a route for it. A page
    // without a route session takes no navigation over.
    const session=typeof publishing==='number';
    if(session)publishing++;
    try{location.assign(url.href);}finally{if(session)publishing--;}
    /*}else{*/location.assign(url.href);
  /*}routed*/}catch{
    /*answer{*/value='failed';
    /*}else{*//*}answer*/console.warn('openURL did nothing. Use an http or https URL or a path starting with a single /.');
  }
  /*answer{*/if(id!=null)focusById(id,key,node=>queueMicrotask(()=>{
    const event=new Event('change');
    Object.defineProperty(event,'target',{value:{value}});
    node.dispatchEvent(event);
  }));/*}else{*//*}answer*/
}
