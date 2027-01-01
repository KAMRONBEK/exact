// Opens the route session at this address, and then lets it answer the Escape.
let regionLeaving;
function regionEscape(){
  if(!regionState.door){regionState.held=regionEscape;return;}
  regionState.held=null;
  if(navigation.transition||regionLeaving&&!regionLeaving.signal.aborted)return;
  const leaving=new AbortController(),{signal}=leaving;
  regionState.door({navigationType:'escape',canIntercept:true,downloadRequest:null,destination:{url:location.origin+regionState.stack.at(-1)[2]+location.hash},signal,
    async intercept({handler}){
      regionLeaving=leaving;
      navigation.addEventListener('navigate',({navigationType,destination})=>{
        /* The session can correct the address as it opens. Any other navigation goes first. */
        if(navigationType!=='replace'||!destination.sameDocument)leaving.abort();
      },{capture:true,signal});
      try{
        await handler();
        if(!signal.aborted)regionState.escape();
      }catch(error){
        if(!signal.aborted)console.error(error);
      }finally{
        leaving.abort();
        if(regionLeaving===leaving)regionLeaving=null;
      }
    }});
}
addEventListener('keydown',e=>{
  if(e.key!=='Escape'||e.defaultPrevented||e._keyModal||regionState.escape||r.querySelector('dialog:modal,:popover-open'))return;
  const page=r.querySelector('[data-route-modal]:not([inert])');
  if(!page)return;
  /*back{*/if(routeBackPress(page)){e.preventDefault();return;}
  /*}else{*//*}back*/if(!window.navigation)return;
  e.preventDefault();
  regionEscape();
});
