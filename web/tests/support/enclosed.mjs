const active = "Array.from(document.querySelectorAll('[role=tabpanel]:not([inert])'), p => p.id)";

export function captureColdPanels(script) {
  return script.replace('const routeSplitMedia=', `globalThis.coldPanels=${active};const routeSplitMedia=`);
}

export async function enclosed(evaluate, send) {
  const read = () => evaluate(`['first','second'].map(name => {
    const n = get('press-' + name);
    return n ? [!!n.closest('[inert]'), getComputedStyle(n).visibility, n.textContent] : null;
  })`);
  const panels = [await evaluate('coldPanels'), await evaluate(active)];
  const states = [await read()], dividers = [];
  for (const [name, ...trail] of [['second', '/second?folder=2', '/second/note'], ['first']]) {
    await evaluate(`document.body.routeCheck.move('select','${name}')`);
    states.push(await read());
    const point = await evaluate(`(() => {
      const b = get('press-${name}')?.getBoundingClientRect();
      return b ? {x:b.x+b.width/2, y:b.y+b.height/2} : null;
    })()`);
    if (point) for (const type of ['mousePressed', 'mouseReleased']) {
      await send('Input.dispatchMouseEvent', {type, ...point, button:'left', clickCount:1});
    }
    for (const url of trail) await evaluate(`document.body.routeCheck.move('push','${url}')`);
    panels.push(await evaluate(active));
    dividers.push(await evaluate(`Array.from(document.querySelectorAll('[role=separator]'), n =>
      [n.closest('[role=tabpanel]').id, document.querySelectorAll('[data-route-list]').length, n.offsetLeft + n.offsetWidth/2])`));
  }
  const visits = await evaluate('document.body.routeCheck.frame().visits.map(([,url])=>url)');
  return {panels, states, dividers, visits, last:await read()};
}

export const wantedEnclosed = {
  panels: [['panel-first'], ['panel-first'], ['panel-second'], ['panel-first']],
  visits: ['/', '/second', '/second?folder=2', '/second/note'],
  dividers: [[['panel-second', 1, 80]], [['panel-first', 1, 80]]],
  states: [
    [[false, 'visible', '0'], null],
    [[true, 'hidden', '0'], [false, 'visible', '0']],
    [[false, 'visible', '1'], [true, 'hidden', '1']],
  ],
  last: [[false, 'visible', '2'], [true, 'hidden', '1']],
};

export async function repeatedVisit(evaluate) {
  return evaluate(`(() => {
    const router = document.body.routeCheck;
    const push = url => router.move('push', url);
    const panes = () => Array.from(document.querySelectorAll('#panel-first [data-exact-visit]'));
    push('/?folder=2');
    push('/');
    const top = panes().map(n => [n.dataset.routeTop, n.inert]);
    push('/first/note');
    const modal = panes().at(-1);
    return {
      visits: router.frame().visits.map(([,url]) => url),
      top,
      modal: modal.dataset.routeModal === modal.dataset.exactVisit,
      inert: panes().map(n => n.inert),
      dividers: document.querySelectorAll('[role=separator]').length,
    };
  })()`);
}
