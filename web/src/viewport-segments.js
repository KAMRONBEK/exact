function watchViewportSegments(axis, changed) {
    const feature = axis + '-viewport-segments';
    const query = (op, n) => matchMedia('(' + feature + op + n + ')');
    const coordinate = axis === 'horizontal' ? 'x' : 'y';
    const rectangles = () => window.viewport?.segments;
    function sample(segments) {
        if (Array.isArray(segments) && segments.length) return new Set(segments.map(rect => rect?.[coordinate])).size;
        // An unknown media feature matches no range, which is the undivided case.
        let low = 1, high = 2;
        while (query(' >= ', high).matches) {
            low = high;
            high *= 2;
            if (high > 4294967295) {
                high = 4294967296;
                break;
            }
        }
        while (low + 1 < high) {
            const mid = Math.floor((low + high) / 2);
            if (query(' >= ', mid).matches) low = mid;
            else high = mid;
        }
        return low;
    }
    let current = sample(rectangles()), media = query(': ', current);
    const refresh = () => {
        const next = sample(rectangles());
        if (next === current) return false;
        current = next;
        if (media) {
            media.removeEventListener('change', update);
            media = query(': ', current);
            media.addEventListener('change', update);
        }
        return true;
    };
    const update = () => { if (refresh()) changed(); };
    // The rectangle API has no event of its own.
    const resize = !media.matches && window.viewport != null && 'segments' in window.viewport;
    if (resize) {
        media = null;
        window.addEventListener('resize', update);
    } else {
        media.addEventListener('change', update);
    }
    return {read: () => current, refresh, close: () => {
        if (resize) window.removeEventListener('resize', update);
        else media.removeEventListener('change', update);
    }};
}
