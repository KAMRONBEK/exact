{
const alert='dialog[role=alertdialog]',preferred='button[data-exact-default]';
function focusTarget(dialog) {
  if(dialog.autofocus||dialog.querySelector('input:not([type=checkbox]),[autofocus]'))return;
  const button=dialog.querySelector(preferred);
  return button?.matches(':disabled,[inert]')?dialog:button;
}
function opening({target:dialog,newState}) {
  if(newState!=='open'||!dialog.matches(alert))return;
  const target=focusTarget(dialog);
  if(target)target.autofocus=true;
  // The opening turn can replace or disable the button before it commits.
  // A cancelled beforetoggle makes no open mutation, so release on the next task.
  const release=()=>{
    observer.disconnect();
    clearTimeout(cancel);
    if(target)target.autofocus=false;
    if(dialog.open)focusTarget(dialog)?.focus({preventScroll:true});
  };
  const observer=new MutationObserver(release),cancel=setTimeout(release);
  observer.observe(dialog,{attributeFilter:['open']});
}
function enter(e) {
  if(e.key!=='Enter'||e.defaultPrevented||e.isComposing||e.keyCode===229||e.altKey||e.ctrlKey||e.metaKey||e.shiftKey)return;
  const field=e.target,dialog=field.closest('dialog');
  if(!dialog?.open||!dialog.matches(alert))return;
  // A submit action wraps the field. A login can name a different form.
  if(field!==dialog&&!field.matches('input:not([type=checkbox],form>input)'))return;
  const button=dialog.querySelector(preferred);
  if(!button)return;
  e.preventDefault();
  if(!e.repeat&&button.getClientRects().length&&!button.closest('[inert]'))button.click();
}
root.addEventListener('beforetoggle',opening,true);
root.addEventListener('keydown',enter);
/*added*/
}
