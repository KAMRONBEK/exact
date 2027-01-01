(()=>{
  const root = /*root*/null, mark = 'data-exact-closing', leaving = new WeakMap();
  /*popover{*/const held = ['display', 'left', 'top', 'width', 'height'];/*}else{*//*}popover*/
  // Runs `close` when the marked element's exit ends. Returns whether an exit is playing.
  function play(node, close) {
    const playing = node.getAnimations().filter(a => a.animationName);
    if (!playing.length) {
      restore(node);
      return false;
    }
    // A hidden page draws no frames, so its animations may not end.
    const finish = () => document.hidden && playing.forEach(a => a.finish());
    const exit = {inert: node.inert};
    leaving.set(node, exit);
    node.inert = true;
    document.addEventListener('visibilitychange', finish);
    Promise.allSettled(playing.map(a => a.finished)).then(() => {
      document.removeEventListener('visibilitychange', finish);
      // Showing the element again has ended this exit already.
      if (leaving.get(node) !== exit) return;
      restore(node);
      close?.();
    });
    return true;
  }
  function restore(node) {
    const exit = leaving.get(node);
    leaving.delete(node);
    node.removeAttribute(mark);
    if (exit) node.inert = exit.inert;
    /*popover{*/for (const name of held) node.style.removeProperty('--exact-exit-' + name);/*}else{*//*}popover*/
  }
  /*dialog{*/
  // A closing dialog stays open and modal until its exit ends. The browser's own close then
  // returns focus and sends one `close`.
  function leave(dialog) {
    if (!dialog.open || document.hidden) return false;
    const focus = dialog.getRootNode().activeElement;
    // Stop the entrance first. It can use the same keyframes, and the browser would continue it.
    dialog.setAttribute(mark, '');
    dialog.getAnimations();
    dialog.setAttribute(mark, 'play');
    const plays = play(dialog, () => dialog.open && dialog.isConnected && dialog.close());
    if (plays) leaving.get(dialog).focus = focus;
    return plays;
  }
  function request(event) {
    if (event.defaultPrevented || !event.cancelable || event.type === 'command' && event.command !== 'close') return;
    if (leave(event.currentTarget)) event.preventDefault();
  }
  // An action shows a dialog that is leaving.
  root.addEventListener('exact-open', ({target}) => {
    const focus = leaving.get(target)?.focus;
    restore(target);
    focus?.focus({preventScroll: true});
  }, true);
  // These events do not bubble. Adding the listener here puts it after the app's own handlers.
  for (const type of ['cancel', 'command', 'exact-close']) root.addEventListener(type, event => {
    const dialog = event.target;
    if (!dialog.matches?.('dialog[data-exact-exit]:not([data-exact-exit=""])')) return;
    if (dialog.hasAttribute(mark)) {
      event.preventDefault();
      event.stopImmediatePropagation();
    } else dialog.addEventListener(type, request, {once: true});
  }, true);
  /*}else{*//*}dialog*/
  /*popover{*/
  // The browser hides a popover at once and forgets the button it was placed by. The mark holds
  // the box where it was while the exit plays.
  const sources = new WeakMap();
  function hold(node, source) {
    // WebKit has forgotten the button already. Name it as the anchor to measure the box.
    const styles = [[node, 'position-anchor'], [source, 'anchor-name']].filter(([element]) => source && element);
    const before = styles.map(([element, name]) => element.style.getPropertyValue(name));
    for (const [element, name] of styles) element.style.setProperty(name, '--exact-exit-anchor');
    const css = getComputedStyle(node), box = node.getBoundingClientRect();
    // An entrance can still scale the box. Its offsets ignore transforms but are whole pixels.
    const scaled = Math.round(box.width) !== node.offsetWidth || Math.round(box.height) !== node.offsetHeight;
    const place = scaled ? [node.offsetLeft, node.offsetTop, node.offsetWidth, node.offsetHeight] : [box.left, box.top, box.width, box.height];
    const [left, top, width, height] = place.map(length => length + 'px');
    const values = [css.display, left, top, width, height];
    styles.forEach(([element, name], i) => element.style.setProperty(name, before[i]));
    held.forEach((name, i) => node.style.setProperty('--exact-exit-' + name, values[i]));
    node.setAttribute(mark, 'play');
  }
  root.addEventListener('beforetoggle', event => {
    const node = event.target;
    if (!node.matches?.('[popover][data-exact-exit]:not([data-exact-exit=""])')) return;
    if (event.newState === 'open') {
      restore(node);
      sources.set(node, /*named{*/node.dataset.exactPosition && node.style.getPropertyValue('position-anchor') !== 'auto' ? null : /*}else{*//*}named*/event.source);
    // A browser that does not name the button cannot hold the box in its place.
    } else if (!document.hidden && sources.get(node) !== undefined) hold(node, sources.get(node));
  }, true);
  root.addEventListener('toggle', event => {
    const node = event.target;
    if (event.newState === 'closed' && node.matches?.(`[popover][${mark}]`)) play(node);
  }, true);
  /*}else{*//*}popover*/
})();
