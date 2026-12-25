function platformSegmentFrames() {
    const segments = window.viewport?.segments;
    // An undivided viewport lists no segments, as on every host.
    return Array.isArray(segments) && segments.length > 1
        ? Array.from(segments, s => [s?.x, s?.y, s?.width, s?.height]) : [];
}
