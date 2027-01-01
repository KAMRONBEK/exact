for (const box of document.querySelectorAll('[data-exact-uniform-fill]')) {
  const canvas = document.createElement('canvas');
  canvas.width = canvas.height = 1;
  canvas.setAttribute('aria-hidden', 'true');
  const paint = canvas.getContext('2d');
  if (!paint) {
    box.dataset.exactUniformFallback = 'context-unavailable';
    continue;
  }

  const fill = box.dataset.exactUniformFill;
  box.style.setProperty('--exact-uniform-fill', fill);
  function show() {
    if (paint.isContextLost?.()) {
      box.dataset.exactUniformFallback = 'context-lost';
      return;
    }
    paint.fillStyle = fill;
    paint.fillRect(0, 0, 1, 1);
    delete box.dataset.exactUniformFallback;
    box.setAttribute('data-exact-uniform-ready', '');
  }

  canvas.addEventListener('contextlost', () => {
    box.removeAttribute('data-exact-uniform-ready');
    box.dataset.exactUniformFallback = 'context-lost';
  });
  canvas.addEventListener('contextrestored', show);
  box.append(canvas);
  show();
}
