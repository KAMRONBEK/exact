function retryMasks() {
  for (const icon of r.querySelectorAll('svg[mask^="url(/assets/"]')) {
    const mask = icon.getAttribute('mask');
    icon.removeAttribute('mask');
    icon.setAttribute('mask', mask);
  }
}
addEventListener('online', retryMasks);
r.addEventListener('exact-retire', () => removeEventListener('online', retryMasks), {once:true});
