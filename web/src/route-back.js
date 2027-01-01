// Presses the control that the root's `navigationBack` names, in the page or outside every page.
function routeBackPress(page){
  const owner=page.closest('[data-sheet-back]'),name=owner?.dataset.sheetBack;
  if(!name)return false;
  const matches=n=>(n.id===name||n.id.startsWith(name+'@'))&&!n.closest('[inert]');
  const control=[...page.querySelectorAll('[id]')].find(matches)||
    [...owner.querySelectorAll('[id]')].find(n=>matches(n)&&!n.closest('[data-route-pane],[data-route-top]'));
  control?.click();
  return !!control;
}
