{
// Shows an image's stand-in as its background until the picture has loaded, then fades from one to
// the other. Animations hold both, so a style that the page writes meanwhile stays the image's own.
const shown=new WeakMap();
const BLANK='url(data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7)';
// Firefox cannot blend two pictures.
const blends=CSS.supports('background-image',`-webkit-cross-fade(${BLANK},${BLANK},50%)`);
const url=text=>text?`url(${JSON.stringify(text)})`:BLANK;
// The background that covers what `object-fit` gives the picture. The second one is never seen: it
// shares the request of the image while that runs, because later a browser can ask the server again
// for a background. The last one only lets the image's colour reach under its padding.
function backdrop(image){
  const {objectFit,objectPosition,paddingLeft,paddingRight,paddingTop,paddingBottom}=getComputedStyle(image);
  const {naturalWidth:w,naturalHeight:h}=image;
  const wide=image.clientWidth-parseFloat(paddingLeft)-parseFloat(paddingRight);
  const high=image.clientHeight-parseFloat(paddingTop)-parseFloat(paddingBottom);
  const own=objectFit==='none'||objectFit==='scale-down'&&w<=wide&&h<=high;
  return picture=>({
    backgroundImage:`${picture},${url(image.src)},${BLANK}`,
    backgroundSize:`${objectFit==='fill'?'100% 100%':own&&w?`${w}px ${h}px`:objectFit==='cover'?'cover':'contain'},0 0,auto`,
    backgroundPosition:objectPosition,
    backgroundRepeat:'no-repeat',
    backgroundOrigin:'content-box',
    backgroundClip:'content-box,content-box,border-box'
  });
}
const away={objectPosition:'-99999px 0'};
function hold(image,look){
  const held=image.animate([look,look],{duration:1,fill:'both'});
  held.pause();
  return held;
}
// A background loads at once, so an image that the browser puts off waits here for its turn.
const near=new IntersectionObserver(entries=>{
  for(const {target,isIntersecting} of entries)if(isIntersecting){near.unobserve(target);start(target)}
},{rootMargin:'50%'});
function start(image){
  shown.get(image)?.abort();
  const end=new AbortController(),{signal}=end,asked=performance.now(),held=[];
  shown.set(image,end);
  signal.addEventListener('abort',()=>held.forEach(animation=>animation.cancel()));
  // The browser has the picture, or there is none to wait for.
  if(!image.getAttribute('src')||image.complete&&image.naturalWidth)return;
  const {exactImagePlaceholder:standIn,exactImageFade}=image.dataset,time=Math.max(0,+exactImageFade||0);
  // WebKit forgets a picture that it must not store once no style names it. The last stand-in went
  // above, so take it again before anything below reads the style.
  if(standIn)held.push(hold(image,{backgroundImage:url(standIn)}));
  const fades=time&&!matchMedia('(prefers-reduced-motion:reduce)').matches&&(blends||!standIn);
  // Firefox writes the `alt` text over the background until the picture is there.
  if(standIn||fades)held.push(hold(image,{...backdrop(image)(url(standIn)),...standIn&&{color:'transparent'}}));
  // The background shares the request of the image only when both begin in the same task, so the
  // browser has to work out the style now. Otherwise it can ask the server for the picture twice.
  getComputedStyle(image).backgroundImage;
  let sign;
  const failed=()=>{
    // The stand-in also takes the place of the browser's sign for a missing picture.
    if(!standIn)end.abort();
    else if(!sign)held.push(sign=hold(image,{content:url(standIn)}));
  };
  // Until then it hides what the browser has: the last picture, or a part of this one.
  const veil=(standIn||fades)&&hold(image,away);
  if(veil)held.push(veil);
  image.addEventListener('error',failed,{signal,once:true});
  image.addEventListener('load',async()=>{
    const waited=performance.now()-asked;
    // The page keeps the stand-in until it can paint the picture.
    await image.decode().catch(()=>{});
    if(signal.aborted)return;
    if(fades&&waited>=50){
      // The backdrop goes where the picture will be, so the picture has to be back, in its own size.
      veil.cancel();
      sign?.cancel();
      const look=backdrop(image),from=url(standIn),to=url(image.currentSrc);
      // WebKit does not interpolate pictures, not even this percentage, so each step is a frame.
      const fade=image.animate(blends?Array.from({length:101},(_,i)=>({...look(`-webkit-cross-fade(${from},${to},${i}%)`),...away,easing:'step-end'})):[{opacity:0},{opacity:getComputedStyle(image).opacity}],time);
      held.push(fade);
      await fade.finished.catch(()=>{});
    }
    end.abort();
  },{signal,once:true});
  // The `error` may still be on its way, and a decoder of the app can then answer it with a picture.
  if(image.complete)failed();
}
function find(records){
  for(const {type,target,attributeName} of records??[]){
    // An image without its picture takes what it has then. A picture that is there needs no stand-in.
    const now=shown.get(target);
    if(type==='attributes'&&now&&(attributeName==='src'||!now.signal.aborted||!target.naturalWidth))start(target);
  }
  for(const image of root.querySelectorAll('img[data-exact-image-placeholder],img[data-exact-image-fade]')){
    if(shown.has(image))continue;
    if(image.loading==='lazy'&&!image.complete){
      shown.set(image,null);
      near.observe(image);
    }else start(image);
  }
}
/*added*/
find();
}
